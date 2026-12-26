// The switch to the other version is a plain link. A press also tips the rocker and puts the lights out, and the browser leaves at once.
export function startSwitch(links) {
  const page = document.documentElement;
  let timer;
  const lights = (on) => { clearTimeout(timer); page.toggleAttribute('data-dark', !on); };
  for (const link of links) link.addEventListener('click', (e) => {
    // With one of these keys the other version opens somewhere else, and here the light stays on.
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    lights(false);
    // If the other version does not answer, nobody sits in the dark.
    timer = setTimeout(lights, 6000, true);
  });
  // Back can bring this page as it was. It has to be v1 again, with the lights on.
  addEventListener('pagehide', () => lights(true));
  addEventListener('pageshow', () => lights(true));
}
