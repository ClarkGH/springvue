import { useAuthStore } from '@/stores/auth'
import router from '@/router'

const BASE = '/api'

export class ApiError extends Error {
  readonly status: number

  constructor(status: number, message: string) {
    super(message)
    this.name = 'ApiError'
    this.status = status
  }
}

function getHeaders(): HeadersInit {
  const auth = useAuthStore()
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
  }
  if (auth.token) {
    headers['Authorization'] = `Bearer ${auth.token}`
  }
  return headers
}

export async function apiFetch(path: string, opts: RequestInit = {}): Promise<Response> {
  const url = path.startsWith('http') ? path : `${BASE}${path.startsWith('/') ? path : '/' + path}`
  const headers = getHeaders()
  return fetch(url, {
    ...opts,
    headers: { ...headers, ...(opts.headers as Record<string, string>) },
  })
}

// Errors are ProblemDetail JSON ({ status, title, detail? }); show detail or title, never the raw body.
function errorMessage(status: number, text: string): string {
  try {
    const problem = JSON.parse(text) as { title?: unknown; detail?: unknown }
    if (typeof problem.detail === 'string' && problem.detail) return problem.detail
    if (typeof problem.title === 'string' && problem.title) return problem.title
  } catch {
    // Not JSON (e.g. a proxy error page): fall through to the status.
  }
  return `Request failed (${status})`
}

export async function apiJson<T>(path: string, opts: RequestInit = {}): Promise<T> {
  const auth = useAuthStore()
  const sentToken = !!auth.token
  const res = await apiFetch(path, opts)
  const text = await res.text()
  if (!res.ok) {
    // A 401 on a request that carried a token means the session is over (expired, or the user is gone).
    // A 401 without one is a failed login, which the login view handles itself.
    if (res.status === 401 && sentToken) {
      auth.clearAuth()
      await router.replace({ name: 'login', query: { expired: '1' } })
    }
    throw new ApiError(res.status, errorMessage(res.status, text))
  }
  if (!text) return undefined as T
  return JSON.parse(text) as T
}
