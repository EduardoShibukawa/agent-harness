/**
 * Owner-answer evidence for the SPEC pre-check (AH-I006-S01, Scope 7).
 *
 * An answer counts when it comes from the chat (a `chat:<id>` the session attested after
 * reading the message again) or from a PR comment that the owner posted, starting with
 * `ANSWER <spec-id> Q<n>:`, with no Claude Code marker and not posted by an app.
 *
 * The GitHub reads go through `gh api`; tests inject their own reader.
 */

export type GhGet = (path: string) => Promise<unknown>;

export const ghApi: GhGet = async (path) => {
  const p = Bun.spawnSync(["gh", "api", path], { stdout: "pipe", stderr: "pipe" });
  if (p.exitCode !== 0) throw new Error(`gh api ${path} exited ${p.exitCode}: ${p.stderr.toString().trim().slice(0, 200)}`);
  return JSON.parse(p.stdout.toString());
};

/** Strings that mark text written by Claude Code (footer, attribution, trailer). */
export const CLAUDE_MARKERS = [
  /Generated (?:by|with) \[?Claude Code\]?/i,
  /claude\.ai\/code/i,
  /claude\.com\/claude-code/i,
  /Co-Authored-By:\s*Claude/i,
];

export interface CommentRef {
  repo: string | null;
  id: string;
}

/** Accepts a comment URL (`.../pull/72#issuecomment-123`), `issuecomment-123` or `123`. */
export function parseCommentRef(ref: string): CommentRef | null {
  const url = ref.match(/^https:\/\/github\.com\/([^/\s]+\/[^/\s]+)\/(?:pull|issues)\/\d+#issuecomment-(\d+)$/);
  if (url) return { repo: url[1], id: url[2] };
  const bare = ref.match(/^(?:issuecomment-)?(\d+)$/);
  return bare ? { repo: null, id: bare[1] } : null;
}

const norm = (s: string): string => s.replace(/\s+/g, " ").trim();

export interface CommentCheck {
  /** "<spec-id> Q<n>" the comment must answer. */
  forRef: string;
  /** The owner's exact words as recorded in the SPEC; compared when given. */
  quote?: string;
  /** Repo used when the ref is a bare id ("owner/name"). */
  repo?: string | null;
  /** Login of the owner; defaults to the repo's owner segment. */
  owner?: string;
  get?: GhGet;
}

/** Returns the failed rules; an empty list means the comment is a valid owner answer. */
export async function checkComment(ref: string, opts: CommentCheck): Promise<string[]> {
  const parsed = parseCommentRef(ref);
  if (!parsed) return [`comment-bad-ref: ${ref}`];
  const repo = parsed.repo ?? opts.repo ?? null;
  if (!repo) return [`comment-no-repo: ${ref}`];
  const owner = (opts.owner ?? repo.split("/")[0]).toLowerCase();
  let c: Record<string, any>;
  try {
    c = (await (opts.get ?? ghApi)(`repos/${repo}/issues/comments/${parsed.id}`)) as Record<string, any>;
  } catch (e) {
    return [`comment-api-error: ${(e as Error).message}`];
  }
  if (!c || typeof c !== "object" || typeof c.body !== "string" || !c.user) return ["comment-api-error: unexpected response"];
  const errors: string[] = [];
  if (String(c.user.login ?? "").toLowerCase() !== owner) errors.push(`comment-wrong-author: ${c.user.login}`);
  if (c.user.type !== "User" || c.performed_via_github_app) errors.push("comment-app-poster");
  if (CLAUDE_MARKERS.some((m) => m.test(c.body))) errors.push("comment-claude-marker");
  const head = c.body.match(/^ANSWER (\S+) (Q\d+):([\s\S]*)$/);
  const [spec, q] = opts.forRef.split(/\s+/);
  if (!head) {
    errors.push("comment-wrong-prefix");
  } else {
    if (head[1] !== spec) errors.push(`comment-wrong-spec: ${head[1]}`);
    if (head[2] !== q) errors.push(`comment-wrong-question: ${head[2]}`);
    if (opts.quote !== undefined && norm(head[3]) !== norm(opts.quote)) errors.push("comment-quote-differs");
  }
  return errors;
}

/** The repo of a checkout, from GITHUB_REPOSITORY or the origin remote. */
export function repoOf(root: string): string | null {
  if (process.env.GITHUB_REPOSITORY) return process.env.GITHUB_REPOSITORY;
  const p = Bun.spawnSync(["git", "-C", root, "remote", "get-url", "origin"], { stdout: "pipe", stderr: "pipe" });
  const m = p.stdout.toString().match(/github\.com[/:]([^/\s]+\/[^/\s]+?)(?:\.git)?\s*$/);
  return m ? m[1] : null;
}
