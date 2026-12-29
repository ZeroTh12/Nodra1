/** Left navigation: page switching plus the sliding active indicator. */

type PageHook = (name: string) => void;
const hooks: PageHook[] = [];

export function onPageShow(hook: PageHook): void {
  hooks.push(hook);
}

function moveIndicator(link: HTMLElement | null, animate: boolean): void {
  const nav = document.querySelector<HTMLElement>('nav');
  const indicator = document.querySelector<HTMLElement>('.nav-indicator');
  if (!nav || !indicator) return;
  if (!link) {
    indicator.style.opacity = '0';
    return;
  }
  if (!animate) indicator.style.transition = 'none';
  indicator.style.opacity = '1';
  indicator.style.transform = `translateY(${link.offsetTop}px)`;
  indicator.style.height = `${link.offsetHeight}px`;
  if (!animate) {
    void indicator.offsetWidth;
    indicator.style.transition = '';
  }
}

export function showPage(name: string): void {
  const a = document.querySelector<HTMLAnchorElement>(`nav a[data-page="${name}"]`);
  if (!a || a.classList.contains('sel')) return;
  const previous = document.querySelector<HTMLElement>('nav a.sel');
  document.querySelectorAll('nav a').forEach((x) => {
    x.classList.remove('sel');
    x.removeAttribute('aria-current');
  });
  a.classList.add('sel');
  a.setAttribute('aria-current', 'page');
  document.querySelectorAll('.page').forEach((p) => p.classList.toggle('on', p.id === 'page-' + name));
  const main = document.querySelector<HTMLElement>('main');
  if (main) main.scrollTop = 0;
  requestAnimationFrame(() =>
    moveIndicator(a, !!previous && document.documentElement.classList.contains('ready')),
  );
  for (const hook of hooks) hook(name);
}

export function initNav(): void {
  const nav = document.querySelector<HTMLElement>('nav');
  if (nav && !nav.querySelector('.nav-indicator')) {
    const indicator = document.createElement('span');
    indicator.className = 'nav-indicator';
    indicator.setAttribute('aria-hidden', 'true');
    nav.append(indicator);
  }
  document.querySelectorAll<HTMLAnchorElement>('nav a').forEach((a) => {
    a.addEventListener('pointerenter', () => a.classList.add('hover'));
    a.addEventListener('pointerleave', () => a.classList.remove('hover'));
    a.addEventListener('click', (e) => {
      e.preventDefault();
      showPage(a.dataset.page || 'general');
    });
  });
  const selected = document.querySelector<HTMLElement>('nav a.sel');
  if (selected) {
    selected.setAttribute('aria-current', 'page');
    // Reading layout here (offsetTop) would force the first full style/layout pass synchronously
    // during boot (~100 ms); wait for the first frame so the page reports ready immediately.
    requestAnimationFrame(() => moveIndicator(selected, false));
  }
  window.addEventListener('resize', () => {
    requestAnimationFrame(() => moveIndicator(document.querySelector<HTMLElement>('nav a.sel'), false));
  });
}

/** Re-positions the sliding indicator after a language or layout change. */
export function syncNavIndicator(): void {
  const selected = document.querySelector<HTMLElement>('nav a.sel');
  requestAnimationFrame(() => moveIndicator(selected, false));
}
