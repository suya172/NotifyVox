import type { VoicevoxSpeakerInfo } from "../types/notifyvox";

export interface SpeakerOption {
  id: number;
  label: string;
}

export interface PerAppSpeakerOption {
  id: number | null;
  label: string;
}

export function buildDefaultSpeakerOptions(
  speakers: VoicevoxSpeakerInfo[],
  currentDefaultId: number
): SpeakerOption[] {
  const options: SpeakerOption[] = [];

  for (const sp of speakers) {
    for (const st of sp.styles) {
      const streamingTag = st.type.toLowerCase() === "streaming_talk" ? "" : " [通常]";
      options.push({
        id: st.id,
        label: `${sp.name} (${st.name})${streamingTag}`,
      });
    }
  }

  if (options.length === 0) {
    options.push({
      id: currentDefaultId,
      label: `スタイル ID: ${currentDefaultId} (VOICEVOX 未取得)`,
    });
  } else if (!options.some((o) => o.id === currentDefaultId)) {
    options.unshift({
      id: currentDefaultId,
      label: `スタイル ID: ${currentDefaultId} (現在の設定・未取得)`,
    });
  }

  return options;
}

export function buildPerAppSpeakerOptions(
  speakers: VoicevoxSpeakerInfo[],
  appStyleIds: (number | null)[]
): PerAppSpeakerOption[] {
  const options: PerAppSpeakerOption[] = [
    { id: null, label: "(既定の話者を使う)" },
  ];

  const knownIds = new Set<number>();
  for (const sp of speakers) {
    for (const st of sp.styles) {
      knownIds.add(st.id);
      options.push({
        id: st.id,
        label: `${sp.name} (${st.name})`,
      });
    }
  }

  for (const sid of appStyleIds) {
    if (sid !== null && !knownIds.has(sid)) {
      knownIds.add(sid);
      options.push({
        id: sid,
        label: `スタイル ID: ${sid} (未取得)`,
      });
    }
  }

  return options;
}

export function isLoopbackEndpoint(endpoint: string): boolean {
  try {
    const parsed = new URL(endpoint.trim());
    const host = parsed.hostname.replace(/^\[|\]$/g, "").toLowerCase();
    if (host === "localhost" || host === "::1" || host === "0:0:0:0:0:0:0:1") {
      return true;
    }
    if (host.startsWith("127.")) {
      return true;
    }
    return false;
  } catch {
    return false;
  }
}
