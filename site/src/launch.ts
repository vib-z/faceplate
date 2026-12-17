export type LaunchLink = { href: string; label: string };

export function productHuntLaunch(url?: string): LaunchLink | null {
  if (!url || !/^https:\/\/www\.producthunt\.com\/products\/[a-z0-9-]+(?:\/launches\/|\?launch=)[a-z0-9-]+$/.test(url)) return null;
  return { href: url, label: "Launched on Product Hunt" };
}
