/**
 * The typed client for `/api/v1`.
 *
 * Components never call `fetch` directly. Going through one place means token
 * refresh, error decoding and the credential cookie are handled once rather than
 * at each call site — and it is what lets the browser behave like the external
 * agents that will consume the same API.
 */

import { apiUrl } from "@/lib/config"
import type { ProblemDetails } from "./types"

/**
 * A failure the API described.
 *
 * Carries the machine-readable `code` and any field errors, so a form can attach
 * a message to the input that caused it rather than showing one banner for
 * everything.
 */
export class ApiError extends Error {
    readonly status: number
    readonly code: string
    readonly fields: { field: string; message: string }[]
    readonly requestId?: string

    constructor(problem: ProblemDetails) {
        super(problem.detail || problem.title)
        this.name = "ApiError"
        this.status = problem.status
        this.code = problem.code
        this.fields = problem.errors ?? []
        this.requestId = problem.request_id
    }

    /** A message for one field, if the API attached one. */
    fieldError(field: string): string | undefined {
        return this.fields.find((error) => error.field === field)?.message
    }

    /** Filtered to field errors, for handing to a form. */
    fieldErrors(): Record<string, string> {
        return Object.fromEntries(
            this.fields.map((error) => [error.field, error.message])
        )
    }
}

/** A transport failure: the API was not reachable, or did not answer with JSON. */
export class NetworkError extends Error {
    constructor(message: string) {
        super(message)
        this.name = "NetworkError"
    }
}

type RequestOptions = {
    method?: "GET" | "POST" | "PATCH" | "PUT" | "DELETE"
    body?: unknown
    /** The access token, when the caller has one. */
    token?: string | null
    signal?: AbortSignal
    /** Passed through so a retried mutation is not applied twice. */
    idempotencyKey?: string
}

/** Query string values, with `undefined` dropped rather than serialised. */
export type Query = Record<string, string | number | boolean | undefined | null>

export function buildQuery(query: Query): string {
    const params = new URLSearchParams()

    for (const [key, value] of Object.entries(query)) {
        if (value === undefined || value === null || value === "") continue
        params.set(key, String(value))
    }

    const rendered = params.toString()
    return rendered ? `?${rendered}` : ""
}

/**
 * Make a request.
 *
 * `credentials: "include"` is what carries the refresh cookie: it is scoped to
 * the auth paths and is the only place the long-lived credential travels.
 */
export async function request<T>(
    path: string,
    options: RequestOptions = {}
): Promise<T> {
    const { method = "GET", body, token, signal, idempotencyKey } = options

    const headers: Record<string, string> = { accept: "application/json" }
    if (body !== undefined) headers["content-type"] = "application/json"
    if (token) headers.authorization = `Bearer ${token}`
    if (idempotencyKey) headers["idempotency-key"] = idempotencyKey

    let response: Response

    try {
        response = await fetch(`${apiUrl()}${path}`, {
            method,
            headers,
            body: body === undefined ? undefined : JSON.stringify(body),
            credentials: "include",
            signal,
        })
    } catch (cause) {
        if (cause instanceof DOMException && cause.name === "AbortError")
            throw cause
        throw new NetworkError(
            "Could not reach StrydeSpot. Check your connection."
        )
    }

    if (response.status === 204) return undefined as T

    const text = await response.text()

    if (!response.ok) {
        // Every failure is a problem document, including a 404 from the router
        // and a 429 from the limiter, so this path is the only error shape.
        try {
            throw new ApiError(JSON.parse(text) as ProblemDetails)
        } catch (cause) {
            if (cause instanceof ApiError) throw cause
            throw new NetworkError(`The server answered ${response.status}.`)
        }
    }

    if (text === "") return undefined as T

    try {
        return JSON.parse(text) as T
    } catch {
        throw new NetworkError("The server's answer could not be read.")
    }
}

export const api = {
    get: <T>(path: string, options?: Omit<RequestOptions, "method" | "body">) =>
        request<T>(path, { ...options, method: "GET" }),
    post: <T>(
        path: string,
        body?: unknown,
        options?: Omit<RequestOptions, "method" | "body">
    ) => request<T>(path, { ...options, method: "POST", body }),
    patch: <T>(
        path: string,
        body?: unknown,
        options?: Omit<RequestOptions, "method" | "body">
    ) => request<T>(path, { ...options, method: "PATCH", body }),
    delete: <T>(
        path: string,
        options?: Omit<RequestOptions, "method" | "body">
    ) => request<T>(path, { ...options, method: "DELETE" }),
}
