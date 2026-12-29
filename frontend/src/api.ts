export interface Ticket {
  summary: string
  description: string
  expected?: string
}
type Rate = number | null
export interface QwenStats {
  hybrid_threshold?:number|null
  qwen_calls?:number
  qwen_per_route?:number|null
  qwen_neighbors?:number|null
  mean_prompt_tokens?:number|null
  max_prompt_tokens?:number|null
  mean_ms?:number|null
  p95_ms?:number|null
}
export interface ModelReport extends QwenStats {
  data_quality?:{
    total:number
    flagged:number
    reviewed:number
    quarantined:number
    version:number
    semantic:boolean
    lexical_threshold:number
    semantic_threshold:number
    counts:Record<string,number>
  }
  name:string
  macro_f1:number
  accuracy:number
  recall_at_3:Rate
  dataset_id?:string
  labels_revision?:number
  n?:number
  routable?:number
  coverage?:Rate
  precision_accepted?:Rate
  quality?:{
    min_predictions:number
    min_lower_bound:number
    classes:Array<{id:string; training?:number; support:number; predicted:number; correct:number; precision:Rate; recall:Rate; wilson_lower:Rate; status:string}>
    recommendations:{judged:number; limit:number; hit_rate:Rate; recall:Rate; mrr:Rate}|null
  }
  calibration?:{pairs:number; queries:number; min_pairs:number; min_queries:number}
  cutoffs?:Array<{id:string; normal:number; raised:number; normal_source:string; raised_source:string}>
}
export interface Report {
  project: string
  train: number
  classes: number
  selected: string
  examples: Ticket[]
  models: ModelReport[]
}
export interface Prediction {
  decision: 'review' | 'suggest'
  reason: string
  score: number
  route: null | { id: string; team: string; system: string; level1: string; level2: string }
  similar: Array<{ id: string; summary: string; score: number }>
}

export async function request<T>(path: string, options?: RequestInit): Promise<T> {
  const response = await fetch(path, { cache: 'no-store', ...options })
  const data = await response.json().catch(() => null)
  if (!response.ok || !data || data.error) {
    throw new Error(data?.error || 'The local routing service did not return a valid response.')
  }
  return data as T
}
