/**
 * Full paths as kopia stores them. POSIX paths start with "/", everything else is a Windows path. A
 * POSIX name may hold a backslash, so a path is never split on both.
 */
export const separatorOf = (path: string): "/" | "\\" => (path.startsWith("/") ? "/" : "\\");

export function withoutEnd(path: string): string {
  const separator = separatorOf(path);
  let end = path.length;
  while (end > 1 && path[end - 1] === separator) end--;
  return path.slice(0, end);
}

export function nameOf(path: string): string {
  const whole = withoutEnd(path);
  return whole.slice(whole.lastIndexOf(separatorOf(path)) + 1);
}

/** The folder above, or null at the top: "C:", "\\server\share", "/". */
export function parentOf(path: string): string | null {
  const whole = withoutEnd(path);
  const at = whole.lastIndexOf(separatorOf(whole));
  if (whole.startsWith("/")) return whole === "/" ? null : whole.slice(0, at) || "/";
  const isTop = whole.startsWith("\\\\") ? whole.slice(2).split("\\").length <= 2 : at < 0;
  return isTop ? null : whole.slice(0, at);
}

/** Whether two folders are the same or one lies in the other, so that a way leads from one to the other. */
export function isOneWay(a: string, b: string): boolean {
  const [one, other] = [a, b].map((path) => {
    const end = separatorOf(path);
    const whole = withoutEnd(path);
    return whole === "/" ? whole : (end === "\\" ? whole.toLowerCase() : whole) + end;
  }) as [string, string];
  return one.startsWith(other) || other.startsWith(one);
}

/** "mkv" of "Film.mkv"; empty for a name without one. */
export const extensionOf = (name: string): string => /\.([^.\\/]+)$/.exec(name)?.[1] ?? "";

/** Every folder from `top` down to `path`, both included. */
export function trail(path: string, top: string): string[] {
  const end = withoutEnd(top);
  const steps: string[] = [];
  for (let at: string | null = path; at && withoutEnd(at) !== end && steps.length < 500; at = parentOf(at)) steps.unshift(at);
  return steps;
}
