import ThreadClient from "./ThreadClient";

export default async function ThreadPage({
  params,
  searchParams,
}: {
  params: Promise<{ id: string }>;
  searchParams: Promise<{ q?: string }>;
}) {
  const { id } = await params;
  const { q } = await searchParams;

  return (
    <main className="flex flex-1 flex-col items-center px-6 py-10">
      <div className="w-full" style={{ maxWidth: "var(--thread-max-width)" }}>
        <ThreadClient id={id} initialQuery={q} />
      </div>
    </main>
  );
}
