(() => {
  const root = document.documentElement;
  root.classList.add('js');
  const system = matchMedia('(prefers-color-scheme: dark)');
  let manual;
  try { manual = sessionStorage.getItem('rich-appearance') } catch {}
  const sun = '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M4.93 4.93l1.42 1.42m11.3 11.3 1.42 1.42m0-14.14-1.42 1.42m-11.3 11.3-1.42 1.42"/>';
  const moon = '<path d="M20.7 14.2A9 9 0 0 1 9.8 3.3a9 9 0 1 0 10.9 10.9Z"/>';
  function apply() {
    const value = manual || (system.matches ? 'dark' : 'light');
    const dark = value === 'dark';
    root.dataset.theme = value;
    for (const source of document.querySelectorAll('source[data-dark]')) {
      source.media = manual ? (dark ? 'all' : 'not all') : '(prefers-color-scheme: dark)';
    }
    for (const button of document.querySelectorAll('button.theme')) {
      const en = root.lang === 'en' || location.hash === '#en';
      const label = dark ? (en ? 'Light theme' : 'Светлая тема') : (en ? 'Dark theme' : 'Тёмная тема');
      button.title = label;
      button.setAttribute('aria-label', label);
      button.innerHTML = '<svg aria-hidden="true" width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">' + (dark ? sun : moon) + '</svg>';
    }
  }
  apply();
  system.addEventListener('change', apply);
  addEventListener('DOMContentLoaded', apply);
  addEventListener('pageshow', () => {
    try { manual = sessionStorage.getItem('rich-appearance') } catch {}
    apply();
  });
  document.addEventListener('click', event => {
    if (!event.target.closest('button.theme')) return;
    manual = root.dataset.theme === 'dark' ? 'light' : 'dark';
    try { sessionStorage.setItem('rich-appearance', manual) } catch {}
    apply();
  });
  window.addEventListener('hashchange', () => setTimeout(apply, 0));
})();
