import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

interface MarkdownPreviewProps {
  content: string;
  assetUrls?: Record<string, string>;
  className?: string;
}

/**
 * Safe Markdown renderer using react-markdown + remark-gfm.
 * Raw HTML is NOT parsed/executed (rehype-raw intentionally omitted) so untrusted
 * converted documents cannot inject scripts or active markup.
 *
 * MD Forge provenance comments (`<!-- page N -->`, `<!-- ocr: ... -->`) are rendered
 * as clean visual indicator badges without modifying the underlying Markdown source.
 */
export function MarkdownPreview({ content, assetUrls, className }: MarkdownPreviewProps) {
  const displayContent = prettifyProvenanceComments(content);

  return (
    <div className={`md-preview ${className ?? ""}`}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          h1: ({ children, ...props }) => (
            <h1 id={headingSlug(children)} {...props}>
              {children}
            </h1>
          ),
          h2: ({ children, ...props }) => (
            <h2 id={headingSlug(children)} {...props}>
              {children}
            </h2>
          ),
          h3: ({ children, ...props }) => (
            <h3 id={headingSlug(children)} {...props}>
              {children}
            </h3>
          ),
          h4: ({ children, ...props }) => (
            <h4 id={headingSlug(children)} {...props}>
              {children}
            </h4>
          ),
          img: ({ src, alt }) => {
            const rawSrc = src ?? "";
            const assetKey = extractAssetFilename(rawSrc);
            const resolved = assetKey && assetUrls ? assetUrls[assetKey] : undefined;
            if (resolved) {
              return (
                <figure className="my-4 border border-[var(--border-color)] bg-[var(--bg-subtle)]/40 p-2">
                  <img
                    src={resolved}
                    alt={alt ?? assetKey ?? "Extracted asset"}
                    className="max-h-[420px] max-w-full object-contain mx-auto block"
                  />
                  {alt && (
                    <figcaption className="mt-1.5 border-t border-[var(--border-color)] pt-1 font-mono text-[10.5px] text-[var(--text-muted)]">
                      {alt}
                    </figcaption>
                  )}
                </figure>
              );
            }
            if (assetKey) {
              return (
                <span className="my-2 inline-flex items-center gap-1.5 border border-dashed border-[var(--border-strong)] bg-[var(--bg-subtle)] px-2.5 py-1 font-mono text-[11px] text-[var(--text-muted)]">
                  Image: {alt || assetKey} ({assetKey})
                </span>
              );
            }
            return (
              <span className="font-mono text-[11px] text-[var(--text-muted)]">
                [Image: {alt || rawSrc}]
              </span>
            );
          },
          code: ({ className: cls, children, ...props }) => {
            const text = String(children ?? "");
            if (!cls && text.startsWith("MDF_PAGE:")) {
              const num = text.replace("MDF_PAGE:", "");
              return (
                <span className="inline-flex items-center border border-[var(--border-color)] bg-[var(--bg-subtle)] px-1.5 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-[0.06em] text-[var(--text-secondary)]">
                  Page {num}
                </span>
              );
            }
            if (!cls && text.startsWith("MDF_OCR:")) {
              const meta = text.replace("MDF_OCR:", "");
              return (
                <span className="inline-flex items-center border border-[var(--accent)]/30 bg-[var(--accent-soft)] px-1.5 py-0.5 font-mono text-[10px] font-medium text-[var(--accent)]">
                  OCR · {meta}
                </span>
              );
            }
            return (
              <code className={cls} {...props}>
                {children}
              </code>
            );
          },
          a: ({ href, children, ...props }) => {
            const safeHref =
              href && /^(https?:\/\/|mailto:|#)/i.test(href) ? href : undefined;
            return (
              <a
                href={safeHref}
                target={safeHref?.startsWith("http") ? "_blank" : undefined}
                rel={safeHref?.startsWith("http") ? "noopener noreferrer" : undefined}
                {...props}
              >
                {children}
              </a>
            );
          },
        }}
      >
        {displayContent}
      </ReactMarkdown>
    </div>
  );
}

function extractAssetFilename(src: string): string | null {
  const m = src.match(/^(?:\.\.\/)?assets\/([^)\s]+)$/);
  return m ? m[1] : null;
}

function prettifyProvenanceComments(md: string): string {
  // Replace `<!-- page N -->` and `<!-- ocr: ... -->` outside fenced code blocks
  const lines = md.split("\n");
  let inFence = false;
  const out = lines.map((line) => {
    const t = line.trimStart();
    if (t.startsWith("```") || t.startsWith("~~~")) {
      inFence = !inFence;
      return line;
    }
    if (inFence) return line;
    const pageMatch = t.match(/^<!--\s*page\s+(\d+)\s*-->$/i);
    if (pageMatch) return `\`MDF_PAGE:${pageMatch[1]}\``;
    const ocrMatch = t.match(/^<!--\s*ocr:\s*(.+?)\s*-->$/i);
    if (ocrMatch) return `\`MDF_OCR:${ocrMatch[1]}\``;
    return line;
  });
  return out.join("\n");
}

function headingSlug(children: React.ReactNode): string {
  const text = extractText(children);
  return text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 64);
}

function extractText(node: React.ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(extractText).join("");
  if (node && typeof node === "object" && "props" in node) {
    const props = (node as { props?: { children?: React.ReactNode } }).props;
    return extractText(props?.children);
  }
  return "";
}
