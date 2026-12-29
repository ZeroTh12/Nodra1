/** Keyboard focus bookmarks for re-rendered row lists. */

export interface FocusBookmark {
  id: string;
  act: string | null;
  index: number;
}

export function focusBookmark(list: HTMLElement): FocusBookmark | null {
  const el = document.activeElement as HTMLElement | null;
  const row = el?.closest<HTMLElement>('[data-row-id]');
  return row && list.contains(row)
    ? {
        id: row.dataset.rowId || '',
        act: el?.dataset.act || null,
        index: Array.from(list.children).indexOf(row),
      }
    : null;
}

export function restoreFocus(
  list: HTMLElement,
  bookmark: FocusBookmark | null,
  fallbackId: string,
  onEmpty?: () => void,
): void {
  if (!bookmark) return;
  const rows = Array.from(list.children) as HTMLElement[];
  const row =
    rows.find((r) => r.dataset.rowId === bookmark.id) ||
    rows[Math.min(bookmark.index, rows.length - 1)];
  let control = bookmark.act
    ? (row?.querySelector(`[data-act="${bookmark.act}"]`) as HTMLElement | null)
    : null;
  // Reaching a reorder boundary must not focus the opposite command: a repeated Enter
  // would move the rule back again. Keep focus on the row until the user tabs onwards.
  if (row && (!bookmark.act || (control as HTMLButtonElement | null)?.disabled)) {
    row.tabIndex = -1;
    row.setAttribute('role', 'group');
    row.setAttribute('aria-label', row.querySelector('.t')?.textContent || '');
    control = row;
  }
  if (!control && row) {
    control = row.querySelector<HTMLElement>('[data-act]:not(:disabled)');
  }
  if (!control) onEmpty?.();
  (control || document.getElementById(fallbackId))?.focus({ preventScroll: true });
}
