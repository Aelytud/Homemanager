// Waits for the dashboard to send the card (theme + bridge + your code), then writes it as this
// document. Nothing else: the bridge inside the written page talks to the dashboard from then on.
(function () {
  var booted = false;
  window.addEventListener('message', function (e) {
    if (e.source !== window.parent || booted) return;
    var m = e.data || {};
    if (m.type !== 'hm:boot' || typeof m.html !== 'string') return;
    booted = true;
    document.open();
    document.write(m.html);
    document.close();
  });
  window.parent.postMessage({ type: 'hm:ready' }, '*');
})();
