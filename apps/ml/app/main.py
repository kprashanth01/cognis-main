"""Cognis ML sidecar: tiered scraping, post-processing, reranking."""

import asyncio
import logging
import re
from typing import Optional

from fastapi import FastAPI
from pydantic import BaseModel

logger = logging.getLogger(__name__)
app = FastAPI(title="cognis-ml", version="0.2.0")


# ── Request / Response models ──────────────────────────────────────────────────

class ScrapeRequest(BaseModel):
    url: str
    render_js: bool = False
    timeout: int = 15


class ScrapeResponse(BaseModel):
    url: str
    title: Optional[str] = None
    text: str
    word_count: int
    status: str   # "ok" | "failed"
    tier_used: str  # "curl" | "crawl4ai" | "scrapling" | "snippet" | "none"


class BatchScrapeRequest(BaseModel):
    urls: list[str]
    render_js: bool = False
    max_concurrency: int = 4


class BatchScrapeResponse(BaseModel):
    results: list[ScrapeResponse]


class RerankRequest(BaseModel):
    query: str
    passages: list[str]
    top_k: int = 8


class RerankResponse(BaseModel):
    indices: list[int]
    scores: list[float]


class YouTubeRequest(BaseModel):
    url: str
    languages: list[str] = ["en", "en-US", "en-GB"]


class YouTubeResponse(BaseModel):
    url: str
    video_id: Optional[str] = None
    title: Optional[str] = None
    text: str
    status: str  # "ok" | "no_transcript" | "failed"


# ── Post-processing ────────────────────────────────────────────────────────────

_BOILERPLATE_RX = re.compile(
    r"(cookie[s]?\s+(policy|notice|consent|banner)"
    r"|accept\s+all\s+cookies"
    r"|subscribe\s+to\s+(our\s+)?newsletter"
    r"|follow\s+us\s+on\s+"
    r"|share\s+this\s+(article|post|story)"
    r"|advertisement"
    r"|sponsored\s+content"
    r"|read\s+more\.{0,3}$"
    r"|click\s+here\s+to)",
    re.IGNORECASE,
)


def clean_text(text: str, max_chars: int = 8000) -> str:
    if not text:
        return ""

    lines = []
    for line in text.split("\n"):
        line = line.strip()
        if len(line) < 25:
            continue
        if _BOILERPLATE_RX.search(line):
            continue
        lines.append(line)

    result = "\n".join(lines)
    result = re.sub(r"\n{3,}", "\n\n", result)

    if len(result) > max_chars:
        cut = result[:max_chars]
        para_break = cut.rfind("\n\n")
        if para_break > int(max_chars * 0.7):
            result = cut[:para_break]
        else:
            result = cut

    return result.strip()


def _title_from_html(html: str) -> Optional[str]:
    m = re.search(r"<title[^>]*>([^<]+)</title>", html, re.IGNORECASE)
    return m.group(1).strip() if m else None


# ── Tier 1: curl_cffi ─────────────────────────────────────────────────────────

async def _tier1_curl(url: str, timeout: int) -> tuple[Optional[str], Optional[str]]:
    """Returns (raw_html, title) or (None, None)."""
    try:
        from curl_cffi.requests import AsyncSession  # type: ignore

        async with AsyncSession() as s:
            r = await s.get(
                url,
                impersonate="chrome120",
                timeout=timeout,
                allow_redirects=True,
                headers={
                    "Accept": "text/html,application/xhtml+xml,*/*;q=0.8",
                    "Accept-Language": "en-US,en;q=0.5",
                    "DNT": "1",
                },
            )
            if r.status_code == 200:
                return r.text, _title_from_html(r.text)
    except Exception as exc:
        logger.debug("tier1 %s: %s", url, exc)
    return None, None


# ── Tier 2: crawl4ai ──────────────────────────────────────────────────────────

async def _tier2_crawl4ai(url: str, timeout: int) -> tuple[Optional[str], Optional[str]]:
    """Returns (markdown_text, title) or (None, None)."""
    try:
        from crawl4ai import AsyncWebCrawler, BrowserConfig, CrawlerRunConfig  # type: ignore

        bcfg = BrowserConfig(headless=True, verbose=False)
        rcfg = CrawlerRunConfig(page_timeout=timeout * 1000)
        async with AsyncWebCrawler(config=bcfg) as crawler:
            result = await crawler.arun(url=url, config=rcfg)
            if result.success and result.markdown:
                title = (result.metadata or {}).get("title")
                return result.markdown, title
    except Exception as exc:
        logger.debug("tier2 %s: %s", url, exc)
    return None, None


# ── Tier 3: scrapling ─────────────────────────────────────────────────────────

async def _tier3_scrapling(url: str, timeout: int) -> tuple[Optional[str], Optional[str]]:
    """Returns (text, title) or (None, None)."""
    try:
        import asyncio
        from scrapling.fetchers import PlayWrightFetcher  # type: ignore

        def _fetch() -> Optional[object]:
            fetcher = PlayWrightFetcher(auto_match=False)
            return fetcher.fetch(url, headless=True, network_idle=True, timeout=timeout * 1000)

        loop = asyncio.get_event_loop()
        page = await loop.run_in_executor(None, _fetch)
        if page:
            text = page.get_all_text(ignore_tags=["script", "style", "nav", "footer"])
            t_el = page.css_first("title")
            return text, (t_el.text if t_el else None)
    except Exception as exc:
        logger.debug("tier3 %s: %s", url, exc)
    return None, None


# ── trafilatura HTML→text ─────────────────────────────────────────────────────

def _html_to_text(html: str) -> str:
    try:
        import trafilatura  # type: ignore

        text = trafilatura.extract(
            html,
            include_comments=False,
            include_tables=True,
            favor_recall=True,
        )
        return text or ""
    except Exception:
        return ""


# ── Main scrape entry point ───────────────────────────────────────────────────

async def scrape_url(url: str, render_js: bool = False, timeout: int = 7) -> ScrapeResponse:
    """
    Default (render_js=False): tier1 curl_cffi + trafilatura only — fast, <2s.
    render_js=True: escalate to crawl4ai then scrapling for JS-heavy pages.
    """
    # Tier 1 — fast HTTP + TLS fingerprint spoof
    html, title = await _tier1_curl(url, min(timeout, 7))
    if html:
        text = clean_text(_html_to_text(html))
        if len(text) >= 100:
            return ScrapeResponse(
                url=url, title=title, text=text,
                word_count=len(text.split()),
                status="ok", tier_used="curl",
            )

    if not render_js:
        # Fast path: no browser. Return whatever we got (could be short/empty).
        return ScrapeResponse(
            url=url, title=title, text=clean_text(_html_to_text(html or "")),
            word_count=0, status="failed" if not html else "ok",
            tier_used="curl",
        )

    # Tier 2 — crawl4ai Playwright (only when render_js=True)
    content, title2 = await _tier2_crawl4ai(url, min(timeout, 20))
    if content and len(content) >= 150:
        text = clean_text(content)
        return ScrapeResponse(
            url=url, title=title2 or title, text=text,
            word_count=len(text.split()),
            status="ok", tier_used="crawl4ai",
        )

    # Tier 3 — scrapling stealth Firefox (only when render_js=True)
    content, title3 = await _tier3_scrapling(url, min(timeout, 25))
    if content and len(content) >= 150:
        text = clean_text(content)
        return ScrapeResponse(
            url=url, title=title3 or title, text=text,
            word_count=len(text.split()),
            status="ok", tier_used="scrapling",
        )

    return ScrapeResponse(
        url=url, title=None, text="",
        word_count=0, status="failed", tier_used="none",
    )


# ── Routes ────────────────────────────────────────────────────────────────────

@app.get("/health")
async def health() -> dict:
    return {"status": "ok", "service": "cognis-ml", "version": "0.2.0"}


@app.post("/scrape", response_model=ScrapeResponse)
async def scrape(req: ScrapeRequest) -> ScrapeResponse:
    return await scrape_url(req.url, req.render_js, req.timeout)


@app.post("/scrape/batch", response_model=BatchScrapeResponse)
async def scrape_batch(req: BatchScrapeRequest) -> BatchScrapeResponse:
    sem = asyncio.Semaphore(req.max_concurrency)

    async def _bounded(url: str) -> ScrapeResponse:
        async with sem:
            return await scrape_url(url, req.render_js)

    results = await asyncio.gather(*[_bounded(u) for u in req.urls])
    return BatchScrapeResponse(results=list(results))


_YT_ID_RX = re.compile(
    r"(?:v=|/shorts/|youtu\.be/|/embed/)([A-Za-z0-9_-]{11})"
)


def _youtube_id(url: str) -> Optional[str]:
    m = _YT_ID_RX.search(url)
    return m.group(1) if m else None


def _format_transcript(entries: list[dict]) -> str:
    lines: list[str] = []
    for e in entries:
        t = float(e.get("start", 0.0))
        m, s = divmod(int(t), 60)
        text = (e.get("text") or "").strip().replace("\n", " ")
        if text:
            lines.append(f"[{m:02d}:{s:02d}] {text}")
    return "\n".join(lines)


@app.post("/youtube/transcript", response_model=YouTubeResponse)
async def youtube_transcript(req: YouTubeRequest) -> YouTubeResponse:
    vid = _youtube_id(req.url)
    if not vid:
        return YouTubeResponse(url=req.url, video_id=None, text="", status="failed")
    try:
        from youtube_transcript_api import YouTubeTranscriptApi  # type: ignore

        loop = asyncio.get_event_loop()

        def _fetch() -> list[dict]:
            return YouTubeTranscriptApi.get_transcript(vid, languages=req.languages)

        entries = await loop.run_in_executor(None, _fetch)
        text = _format_transcript(entries)
        return YouTubeResponse(
            url=req.url, video_id=vid, text=text,
            status="ok" if text else "no_transcript",
        )
    except Exception as exc:
        logger.warning("youtube transcript failed for %s: %s", vid, exc)
        return YouTubeResponse(url=req.url, video_id=vid, text="", status="failed")


@app.post("/rerank", response_model=RerankResponse)
async def rerank(req: RerankRequest) -> RerankResponse:
    if not req.passages:
        return RerankResponse(indices=[], scores=[])

    try:
        from sentence_transformers import CrossEncoder  # type: ignore

        model = CrossEncoder("BAAI/bge-reranker-v2-m3", max_length=512)
        pairs = [[req.query, p] for p in req.passages]
        raw_scores = model.predict(pairs).tolist()
        ranked = sorted(enumerate(raw_scores), key=lambda x: x[1], reverse=True)
        top = ranked[: req.top_k]
        return RerankResponse(
            indices=[i for i, _ in top],
            scores=[float(s) for _, s in top],
        )
    except Exception as exc:
        logger.warning("CrossEncoder failed, using identity order: %s", exc)
        n = min(req.top_k, len(req.passages))
        return RerankResponse(
            indices=list(range(n)),
            scores=[1.0 - i * 0.05 for i in range(n)],
        )
