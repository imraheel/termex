// The path saved for a private key picked in the file dialog. Keys under the home folder are
// saved as `~/…` with forward slashes, so a synced profile works on every computer (the
// backend expands `~` for the local user; Windows accepts `/` too).

export function tildePath(path: string, home: string | null): string {
  if (!home) return path;
  const base = home.replace(/[\\/]+$/, '');
  if (!base || !path.startsWith(base)) return path;
  const rest = path.slice(base.length);
  if (rest === '') return '~';
  if (rest[0] !== '/' && rest[0] !== '\\') return path; // `/Users/me2` is not under `/Users/me`
  return `~/${rest.slice(1).replace(/\\/g, '/')}`;
}
