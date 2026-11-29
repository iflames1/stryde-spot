import ReactMarkdown from "react-markdown"
import remarkGfm from "remark-gfm"
import { cn } from "@/lib/utils"

/** Elements that should never be interactive chrome. */
type NodeProps = { node?: unknown }

/**
 * Markdown, rendered safely.
 *
 * Raw HTML is deliberately not enabled: submissions are written by contributors
 * and read by organizations, and a stored `<script>` that a reviewer's browser
 * executes is the one failure this component must make impossible. `skipHtml`
 * drops any HTML node, and the default URL transform refuses `javascript:` and
 * other non-navigable schemes.
 *
 * GFM covers the formatting a written deliverable actually needs — tables, task
 * lists, strikethrough, fenced code — without a second syntax for writers to
 * learn. Presentation lives in `.markdown-body` in `globals.css`, so the reading
 * experience is one stylesheet rather than one component per element.
 */
export function Markdown({
    children,
    className,
}: {
    children: string
    className?: string
}) {
    return (
        <div className={cn("markdown-body", className)}>
            <ReactMarkdown
                remarkPlugins={[remarkGfm]}
                skipHtml
                components={{
                    // External links open away from the page being reviewed and
                    // never hand the opener a reference to it.
                    a: ({
                        node: _node,
                        href,
                        ...props
                    }: NodeProps &
                        React.AnchorHTMLAttributes<HTMLAnchorElement>) => {
                        void _node
                        const external = Boolean(
                            href && /^https?:\/\//i.test(href)
                        )
                        return (
                            <a
                                href={href}
                                target={external ? "_blank" : undefined}
                                rel={
                                    external ? "noreferrer noopener" : undefined
                                }
                                {...props}
                            />
                        )
                    },
                }}
            >
                {children}
            </ReactMarkdown>
        </div>
    )
}
