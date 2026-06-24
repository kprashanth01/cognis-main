# Scraper Agent

Purpose: retrieve and normalize source content.

Responsibilities:
- Check document cache before scraping.
- Scrape pages with bounded timeouts.
- Extract readable text and metadata.
- Mark blocked, failed, thin, or duplicate pages.
- Store successful text in the document cache.

Rules:
- Do not block the whole run on one source.
- Preserve original URL, title, fetched time, and extraction quality.
- Keep raw extracted content separate from model-written notes.
