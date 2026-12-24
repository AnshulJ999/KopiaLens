export type System = "windows" | "macos" | "linux";
export const LISTS = ["temp", "caches", "dev", "logs", "vm", "system", "programs", "games", "installers"] as const;
export type ListId = (typeof LISTS)[number];

interface ReadyList {
  /**
   * Ticked at first: what comes back by itself, or, for virtual machines, what would copy most of
   * itself again every day. The rest is up to the user.
   */
  on: boolean;
  /** Only worth offering for a whole drive. */
  drive?: boolean;
  /** As kopia reads them: with a slash inside, a rule starts at the backed-up folder, and "**" stands for any folders above. */
  rules: Partial<Record<System, readonly string[]>>;
}

const every = (...rules: string[]) => ({ windows: rules, macos: rules, linux: rules });

/** Ready-made exclusion rules. Names are only used where nobody calls their own folder that. */
export const READY: Record<ListId, ReadyList> = {
  temp: {
    on: true,
    rules: {
      windows: ["**/AppData/Local/Temp/", "**/AppData/LocalLow/Temp/", "**/AppData/Local/CrashDumps/", "*.tmp", "~$*"],
      macos: ["*.tmp", "~$*", ".Trash/", ".DS_Store"],
      linux: ["/tmp/", "/var/tmp/", "*.tmp", ".Trash-*/", "**/.local/share/Trash/"],
    },
  },
  caches: {
    on: true,
    rules: {
      windows: ["Cache/", "Code Cache/", "GPUCache/", "CacheStorage/", "CachedData/", "DawnCache/", "D3DSCache/", "INetCache/", "Package Cache/"],
      macos: ["**/Library/Caches/", "Cache/", "Code Cache/", "GPUCache/", "CacheStorage/", "CachedData/"],
      linux: [".cache/", "/var/cache/", "Cache/", "Code Cache/", "GPUCache/", "CacheStorage/", "CachedData/"],
    },
  },
  dev: { on: true, rules: every("node_modules/", ".venv/", "__pycache__/", "**/.gradle/caches/", "**/.nuget/packages/", "**/.cargo/registry/", "**/.m2/repository/", "**/AppData/Local/npm-cache/") },
  logs: { on: true, rules: every("*.log") },
  vm: { on: true, rules: every("*.vhdx", "*.vhd", "*.vmdk", "*.vdi", "*.qcow2") },
  system: {
    on: true, drive: true,
    rules: {
      windows: ["/Windows/", "/Windows.old/", "/pagefile.sys", "/hiberfil.sys", "/swapfile.sys", "/$Recycle.Bin/", "/$RECYCLE.BIN/", "/System Volume Information/", "/Recovery/", "/PerfLogs/"],
      macos: ["/System/", "/private/var/vm/", "/.Spotlight-V100/", "/.fseventsd/"],
      linux: ["/proc/", "/sys/", "/dev/", "/run/", "/lost+found/", "/swapfile", "/swap.img", "/var/lib/docker/overlay2/"],
    },
  },
  programs: { on: false, drive: true, rules: { windows: ["/Program Files/", "/Program Files (x86)/"], macos: ["/Applications/"], linux: ["/usr/", "/opt/", "/snap/"] } },
  games: { on: false, rules: every("**/steamapps/common/", "**/steamapps/shadercache/") },
  installers: { on: false, rules: every("*.msi", "*.msix", "*.iso", "*.dmg") },
};

/** The rules that are in effect already, and one the user typed, stand among the lists by these names. */
export const NOW = "now";
const OWN = "own:";
export const ownId = (rule: string): string => OWN + rule;
export const ruleOf = (id: string): string | null => (id.startsWith(OWN) ? id.slice(OWN.length) : null);
export const isReady = (id: string): id is ListId => id in READY;

export const rulesOf = (id: string, system: System): readonly string[] => {
  const own = ruleOf(id);
  return own === null ? (isReady(id) ? READY[id].rules[system] ?? [] : []) : [own];
};
