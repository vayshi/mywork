// ── Tag helpers (P1-1) ──────────────────────────────────
// Tags are stored as a JSON array string on task_subs / kanban_cards.
// No master table: color is derived deterministically from the tag name so
// that the same tag always gets the same hue across sessions and projects.

/** Parse a tags field (JSON array string, or legacy comma-separated) into a clean string[]. */
export function parseTags(tags: string | null | undefined): string[] {
  if (!tags) return [];
  const raw = tags.trim();
  if (!raw) return [];
  try {
    const arr = JSON.parse(raw);
    if (Array.isArray(arr)) {
      return arr.map((t) => String(t).trim()).filter(Boolean);
    }
  } catch {
    // tolerate comma/space separated legacy values
    return raw.split(/[,，]/).map((t) => t.trim()).filter(Boolean);
  }
  return [];
}

/** Serialize a tag list into the stored JSON array string (deduped, trimmed, order preserved). */
export function serializeTags(tags: string[]): string {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const t of tags) {
    const v = t.trim();
    if (v && !seen.has(v)) {
      seen.add(v);
      out.push(v);
    }
  }
  return JSON.stringify(out);
}

/** Deterministic hue (0-359) from a tag name via a simple stable hash. */
export function tagHue(name: string): number {
  let h = 0;
  const s = name.trim().toLowerCase();
  for (let i = 0; i < s.length; i++) {
    h = (h * 31 + s.charCodeAt(i)) % 360;
  }
  return h;
}
