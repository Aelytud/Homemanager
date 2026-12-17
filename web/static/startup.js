// Keep a failed bootstrap recoverable without reloading an active dashboard.
(() => {
  const root = document.getElementById('app-root');
  const notice = document.getElementById('startup-error');
  if (!root || !notice) return;
  const key = 'homemanager.startup.retry';
  const started = () => root.querySelector(':scope > :not(script, style, link)');
  const btn = notice.querySelector('button');
  if (btn) btn.onclick = () => location.reload();
  function check() {
    if (started()) return;
    notice.hidden = false;
    try {
      if (Date.now() - Number(sessionStorage.getItem(key) || 0) > 60000) {
        sessionStorage.setItem(key, String(Date.now()));
        location.reload();
      }
    } catch { /* Manual reload remains available when storage is disabled. */ }
  }
  const timer = setTimeout(check, 15000);
  const observer = new MutationObserver(() => {
    if (!started()) return;
    clearTimeout(timer);
    notice.hidden = true;
    observer.disconnect();
  });
  observer.observe(root, { childList: true });
  window.addEventListener('unhandledrejection', event => {
    if (/dynamically imported module|module script|importing a module/i.test(String(event.reason))) setTimeout(check, 2000);
  });
})();
