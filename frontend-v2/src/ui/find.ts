/** Edit distance between two words is at most `most`: a letter added, left out or changed counts as one. */
function isNear(a: string, b: string, most: number): boolean {
  if (Math.abs(a.length - b.length) > most) return false;
  let before = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const now = [i];
    for (let j = 1; j <= b.length; j++) {
      now.push(Math.min((before[j] ?? 0) + 1, (now[j - 1] ?? 0) + 1, (before[j - 1] ?? 0) + (a[i - 1] === b[j - 1] ? 0 : 1)));
    }
    if (Math.min(...now) > most) return false;
    before = now;
  }
  return (before[b.length] ?? most + 1) <= most;
}

export interface Found {
  /** 3: the exact words. 2: every word. 1: every word closely, by its start or one letter off. 0: not at all. */
  tier: 0 | 1 | 2 | 3;
  /** The text to show around. */
  at: string;
}
const NOT: Found = { tier: 0, at: "" };

/** How well `text`, in lower case, answers a search. */
export function find(text: string, search: string): Found {
  const words = search.split(/\s+/).filter(Boolean);
  if (!words.length) return NOT;
  if (text.includes(search)) return { tier: 3, at: search };
  if (words.every((w) => text.includes(w))) return { tier: 2, at: words[0] ?? "" };
  const tokens = text.match(/[\p{L}\p{N}]+/gu) ?? [];
  let at = "";
  for (const w of words) {
    const near = text.includes(w) ? w : w.length < 3 ? undefined : tokens.find((x) => x.startsWith(w) || isNear(x, w, w.length >= 7 ? 2 : 1));
    if (near === undefined) return NOT;
    at ||= near;
  }
  return { tier: 1, at };
}
