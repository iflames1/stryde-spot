"use client"

import { useCallback, useRef, useState } from "react"
import {
    Bold,
    Code,
    Eye,
    Heading2,
    Italic,
    Link2,
    List,
    ListOrdered,
    Pencil,
    Quote,
    SquareCode,
} from "lucide-react"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"
import { cn } from "@/lib/utils"
import { Markdown } from "./markdown"

/**
 * Writing a deliverable.
 *
 * Markdown rather than a document model: it survives a copy-paste into a review
 * comment, it stores as one text column, and a reader who does not open the
 * editor can still read it. The toolbar exists because not everybody knows the
 * syntax, not because the syntax is the interface — every control inserts the
 * same characters a writer could type.
 *
 * Formatting is applied to the current selection, so a control acts on what is
 * selected and never on the whole field. The textarea keeps native undo, which a
 * contenteditable editor would have to reimplement.
 *
 * Media is intentionally absent. Evidence already carries links and files; a
 * later attachment field belongs beside this editor, not inside the text.
 */
export function MarkdownEditor({
    id,
    value,
    onChange,
    placeholder = "Write the longer version of what you did…",
    rows = 14,
    className,
}: {
    id?: string
    value: string
    onChange: (value: string) => void
    placeholder?: string
    rows?: number
    className?: string
}) {
    const ref = useRef<HTMLTextAreaElement>(null)
    const [mode, setMode] = useState<"write" | "preview">("write")

    /** Put the caret back where the edit happened, after React re-renders. */
    const restore = useCallback((start: number, end: number) => {
        requestAnimationFrame(() => {
            const element = ref.current
            if (!element) return
            element.focus()
            element.setSelectionRange(start, end)
        })
    }, [])

    /** Wrap the selection, or insert the placeholder when nothing is selected. */
    const wrap = useCallback(
        (before: string, after: string, fallback: string) => {
            const element = ref.current
            const value_ = value
            const start = element?.selectionStart ?? value_.length
            const end = element?.selectionEnd ?? value_.length
            const selected = value_.slice(start, end) || fallback

            onChange(
                value_.slice(0, start) +
                    before +
                    selected +
                    after +
                    value_.slice(end)
            )
            restore(
                start + before.length,
                start + before.length + selected.length
            )
        },
        [onChange, restore, value]
    )

    /** Prefix every line the selection touches, which is how markdown blocks work. */
    const prefixLines = useCallback(
        (prefix: string, ordered = false) => {
            const element = ref.current
            const text = value
            const start = element?.selectionStart ?? text.length
            const end = element?.selectionEnd ?? text.length

            const lineStart = text.lastIndexOf("\n", start - 1) + 1
            const lineEndIndex = text.indexOf("\n", end)
            const lineEnd = lineEndIndex === -1 ? text.length : lineEndIndex

            const block = text.slice(lineStart, lineEnd)
            const lines = (block === "" ? [""] : block.split("\n")).map(
                (line, index) => {
                    if (ordered) return `${index + 1}. ${line}`
                    return `${prefix}${line}`
                }
            )

            const replacement = lines.join("\n")
            onChange(
                text.slice(0, lineStart) + replacement + text.slice(lineEnd)
            )
            restore(lineStart, lineStart + replacement.length)
        },
        [onChange, restore, value]
    )

    function onKeyDown(event: React.KeyboardEvent<HTMLTextAreaElement>) {
        if (!(event.metaKey || event.ctrlKey)) return

        const key = event.key.toLowerCase()
        if (key === "b") {
            event.preventDefault()
            wrap("**", "**", "bold text")
        } else if (key === "i") {
            event.preventDefault()
            wrap("_", "_", "italic text")
        } else if (key === "k") {
            event.preventDefault()
            wrap("[", "](https://)", "link text")
        }
    }

    return (
        <div
            className={cn(
                "overflow-hidden rounded-lg border border-border bg-background focus-within:border-ring",
                className
            )}
        >
            <div
                role="toolbar"
                aria-label="Formatting"
                className="flex flex-wrap items-center gap-0.5 border-b border-border bg-muted/40 px-1.5 py-1"
            >
                <ToolButton
                    label="Bold"
                    onClick={() => wrap("**", "**", "bold text")}
                >
                    <Bold aria-hidden className="size-4" />
                </ToolButton>
                <ToolButton
                    label="Italic"
                    onClick={() => wrap("_", "_", "italic text")}
                >
                    <Italic aria-hidden className="size-4" />
                </ToolButton>
                <ToolButton label="Heading" onClick={() => prefixLines("## ")}>
                    <Heading2 aria-hidden className="size-4" />
                </ToolButton>

                <Separator />

                <ToolButton
                    label="Bulleted list"
                    onClick={() => prefixLines("- ")}
                >
                    <List aria-hidden className="size-4" />
                </ToolButton>
                <ToolButton
                    label="Numbered list"
                    onClick={() => prefixLines("", true)}
                >
                    <ListOrdered aria-hidden className="size-4" />
                </ToolButton>
                <ToolButton label="Quote" onClick={() => prefixLines("> ")}>
                    <Quote aria-hidden className="size-4" />
                </ToolButton>

                <Separator />

                <ToolButton
                    label="Inline code"
                    onClick={() => wrap("`", "`", "code")}
                >
                    <Code aria-hidden className="size-4" />
                </ToolButton>
                <ToolButton
                    label="Code block"
                    onClick={() => wrap("\n```\n", "\n```\n", "code")}
                >
                    <SquareCode aria-hidden className="size-4" />
                </ToolButton>
                <ToolButton
                    label="Link"
                    onClick={() => wrap("[", "](https://)", "link text")}
                >
                    <Link2 aria-hidden className="size-4" />
                </ToolButton>

                <div
                    role="group"
                    aria-label="Editor view"
                    className="ml-auto flex items-center gap-0.5 rounded-md bg-background p-0.5"
                >
                    <ModeButton
                        active={mode === "write"}
                        onClick={() => setMode("write")}
                    >
                        <Pencil aria-hidden className="size-3.5" />
                        Write
                    </ModeButton>
                    <ModeButton
                        active={mode === "preview"}
                        onClick={() => setMode("preview")}
                    >
                        <Eye aria-hidden className="size-3.5" />
                        Preview
                    </ModeButton>
                </div>
            </div>

            {mode === "write" ? (
                <Textarea
                    ref={ref}
                    id={id}
                    value={value}
                    onChange={(event) => onChange(event.target.value)}
                    onKeyDown={onKeyDown}
                    placeholder={placeholder}
                    rows={rows}
                    className="field-sizing-fixed min-h-40 resize-y rounded-none border-0 bg-transparent px-3 py-3 text-sm leading-relaxed shadow-none focus-visible:ring-0"
                />
            ) : (
                <div
                    role="region"
                    aria-label="Preview"
                    className="min-h-40 px-3 py-3"
                >
                    {value.trim() === "" ? (
                        <p className="text-sm text-muted-foreground">
                            Nothing to preview yet.
                        </p>
                    ) : (
                        <Markdown>{value}</Markdown>
                    )}
                </div>
            )}

            <div className="flex items-center justify-between gap-3 border-t border-border px-3 py-1.5 text-xs text-muted-foreground">
                <span>Markdown supported</span>
                <span data-numeric>
                    {value.length.toLocaleString()} characters
                </span>
            </div>
        </div>
    )
}

function ToolButton({
    label,
    onClick,
    children,
}: {
    label: string
    onClick: () => void
    children: React.ReactNode
}) {
    return (
        <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={label}
            title={label}
            onClick={onClick}
        >
            {children}
        </Button>
    )
}

function ModeButton({
    active,
    onClick,
    children,
}: {
    active: boolean
    onClick: () => void
    children: React.ReactNode
}) {
    return (
        <button
            type="button"
            aria-pressed={active}
            onClick={onClick}
            className={cn(
                "inline-flex items-center gap-1 rounded-[min(var(--radius-md),10px)] px-2 py-1 text-xs font-medium transition-colors",
                active
                    ? "bg-secondary text-foreground"
                    : "text-muted-foreground hover:text-foreground"
            )}
        >
            {children}
        </button>
    )
}

function Separator() {
    return <span aria-hidden className="mx-1 h-4 w-px bg-border" />
}
