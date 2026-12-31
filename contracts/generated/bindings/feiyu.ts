// Generated from contracts/feiyu.toml — DO NOT EDIT

export interface ContractMeta { schemaVersion: number; buildIdRule: string; }

export interface ResolveRequest {
  url: string;
  trace_id: string;
  quality: string;
}

export interface ResolveResult {
  track_id: string;
  playable_url: string;
  duration_ms: number;
  error_code: string | null;
}

export interface PlaybackState {
  track_id: string;
  state: string;
  position_ms: number;
  trace_id: string;
}

export type FeatureFlag = 'android_auto' | 'native_queue' | 'vbr_seek' | 'http_cleartext_whitelist';

