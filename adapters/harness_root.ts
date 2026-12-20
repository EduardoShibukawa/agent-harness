import { existsSync } from "node:fs";
import { dirname, join } from "node:path";

/** A directory carries a harness contract via `.harness/config.yaml` or legacy `harness.yaml`. */
export function hasHarnessConfig(dir: string): boolean {
  return existsSync(join(dir, ".harness", "config.yaml")) || existsSync(join(dir, "harness.yaml"));
}

/** Walk parent dirs to the nearest harness contract, stopping at the git root. */
export function findHarnessRoot(start: string): string | null {
  let dir = start;
  while (true) {
    if (hasHarnessConfig(dir)) return dir;
    if (existsSync(join(dir, ".git"))) return null;
    const parent = dirname(dir);
    if (parent === dir) return null;
    dir = parent;
  }
}
