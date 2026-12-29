/**
 * Breaks the import cycle between the page modules (which commit changes) and `main.ts` (which
 * owns the commit pipeline: render derived state, then post to the host).
 */
type CommitFn = (path: string) => void;

let impl: CommitFn = () => {};

export function bindCommit(fn: CommitFn): void {
  impl = fn;
}

export function commit(path: string): void {
  impl(path);
}
