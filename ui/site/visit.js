// Counts the visit in our Umami: the page, the site it was reached from, the
// language and the size of the screen. Instead of Umami's own script, which
// also sends the title, and in the designer that is the name of the report.
// No cookies, and nothing for browsers that ask not to be tracked.
{
  const { umami, website, host } = document.currentScript.dataset;
  const asked = navigator.doNotTrack === '1' || navigator.globalPrivacyControl;
  if (location.hostname === host && !asked) {
    const payload = {
      website,
      hostname: host,
      url: location.pathname,
      referrer: document.referrer && new URL(document.referrer).origin,
      language: navigator.language,
      screen: `${screen.width}x${screen.height}`,
    };
    fetch(`${umami}/api/send`, {
      method: 'POST',
      body: JSON.stringify({ type: 'event', payload }),
      credentials: 'omit',
      keepalive: true,
    }).catch(() => {});
  }
}
