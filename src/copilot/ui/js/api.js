export class ApiError extends Error {
  constructor(message, status = 0, requestId = null, retryAfter = null) {
    super(requestId ? `${message} (request ${requestId})` : message);
    this.status = status;
    this.requestId = requestId;
    this.retryAfter = retryAfter;
  }
}

export function requestId() {
  return window.crypto.randomUUID?.() ?? Array.from(crypto.getRandomValues(new Uint8Array(16)),
    byte => byte.toString(16).padStart(2, "0")).join("");
}

export async function request(path, {method = "GET", body, customer, signal} = {}) {
  const id = requestId();
  const headers = {"X-Request-Id": id, Accept: "application/json"};
  if (customer) headers["X-Customer-Id"] = customer;
  if (body !== undefined) headers["Content-Type"] = "application/json";
  let response;
  try {
    response = await fetch(path, {method, headers, signal, cache: "no-store",
      body: body === undefined ? undefined : JSON.stringify(body)});
  } catch (error) {
    if (error.name === "AbortError") throw error;
    throw new ApiError("Server unavailable. Check the connection and try again.", 0, id);
  }
  const data = await response.json().catch(() => null);
  if (!response.ok || data === null) {
    throw new ApiError(typeof data?.detail === "string" ? data.detail : `Server request failed (${response.status}).`,
      response.status, response.headers.get("X-Request-Id") || id, response.headers.get("Retry-After"));
  }
  return data;
}

export const customerPath = id => `/api/customers/${encodeURIComponent(id)}`;
export function historyPath(id, conversation, filters = {}) {
  const query = new URLSearchParams(Object.entries(filters).filter(([, value]) => value != null));
  return `${customerPath(id)}/conversations${conversation ? `/${encodeURIComponent(conversation)}` : ""}` +
    (query.size ? `?${query}` : "");
}
export function approvalsPath(id, filters = {}) {
  const query = new URLSearchParams(Object.entries(filters).filter(([, value]) => value != null));
  return `${customerPath(id)}/approvals` + (query.size ? `?${query}` : "");
}
