import type { Report } from './api'

type Role = 'admin' | 'operator' | 'viewer' | 'project_admin' | 'ml_engineer'

export interface Session {
  display?: string
  user: string
  projects: string[]
  role: Role
  roles?: Record<string, Role>
}

export type Fields = Record<string, string | string[]>
export interface RouteMetadata {
  name?:string
  description?:string
  keywords?:string[]
  exclude?:string[]
}

export function routeLabel(profile:Profile, id:string) {
  const name=profile.route_metadata?.[id]?.name
  return name && name!==id ? name+' · '+id : id
}

export function metadataDraft(data?:RouteMetadata) {
  return {
    name:data?.name??'', description:data?.description??'',
    keywords:data?.keywords?.join('\n')??'', exclude:data?.exclude?.join('\n')??''
  }
}

type MetadataDraft=ReturnType<typeof metadataDraft>
function terms(raw:string) {
  return raw.split('\n').map(s=>s.trim()).filter(Boolean)
}

export function metadataProblem(data:MetadataDraft) {
  const keywords=terms(data.keywords), exclude=terms(data.exclude)
  if ([...data.name.trim()].length>120) return 'Use at most 120 characters for the display name.'
  if ([...data.description.trim()].length>1000) return 'Use at most 1,000 characters for the description.'
  if (Object.values(data).some(s=>/(?!\n)[\p{Cc}\u2028\u2029]/u.test(s)) || data.name.includes('\n'))
    return 'Remove tabs and control characters.'
  if (keywords.length>12 || exclude.length>12) return 'Enter at most 12 phrases in each list.'
  const phrases=[...keywords,...exclude].map(s=>s.toLowerCase())
  if ([...keywords,...exclude].some(s=>[...s].length>120)) return 'Each phrase can have at most 120 characters.'
  if (new Set(phrases).size!==phrases.length) return 'Duplicate or conflicting route terms'
  return ''
}

function routeMetadata(data:MetadataDraft) {
  const name=data.name.trim(),description=data.description.trim()
  const keywords=terms(data.keywords), exclude=terms(data.exclude)
  return {
    ...(name && {name}), ...(description && {description}),
    ...(keywords.length && {keywords}), ...(exclude.length && {exclude})
  }
}

export type ClassPolicy = {
  mode: 'manual' | 'next' | 'threshold'
  minimum: number
  excluded: Fields[]
}

export function defaultPolicy(): ClassPolicy {
  return {mode:'manual', minimum:5, excluded:[]}
}

export interface Profile {
  connection?: string
  new_classes?: ClassPolicy
  project: string
  issue_type: string
  features: string[]
  class_fields: string[]
  routes: Record<string, Fields>
  route_metadata?:Record<string,RouteMetadata>
  training_jql?: string
  aliases?: Array<{outputs: Fields, route: string}>
  rules: Array<{ when: Record<string,string>; any_of?: Record<string,string>[]; minimum_confidence?: number; route: string }>
  search?: {limit:number,jql?:string,raised?:number,raised_per_route?:Record<string,number>,minimum?:number|null,per_route:Record<string,number>,comment_template:string}
  write_enabled: false
}

export type Tuning = {min_df:number,quantile:number,hybrid:boolean}
export interface Project {
  simulator:boolean
  connection_name:string
  activation: {model:string,min_train_per_route?:number,min_samples:number,min_accuracy:number,min_macro_f1:number} | null
  evaluation: {result:string,smallest_train?:number,n?:number,accuracy?:number,macro_f1?:number} | null
  qwen: 'disabled' | 'ready' | 'offline'
  qwen_name: string
  hybrid_name?: string
  lora: 'disabled' | 'ready' | 'offline'
  lora_name: string
  profile: Profile
  revision: number
  yaml: string
  model: string | null
  previous: string | null
  candidate: boolean
  trained: boolean
  models: Report['models']
  active_report?: Report['models'][number] | null
  sample: string
  model_sample?: string
}

export interface Decision {
  classifier_stage?: 'word' | 'qwen' | 'qwen_unavailable' | 'qwen_input_too_long'
  decision: 'review' | 'suggest'
  reason: string
  route: string | null
  outputs: Fields
  ticket?:{summary:string,description:string|null}
  comment_preview?:string|null
  similar: Array<{ id: string; summary: string; score: number }>
}

export type TrainingOptions = {
  mode:'basic'|'hybrid'|'qwen'
  threshold:number|undefined
  retrieve:boolean
  neighbors:number
  limit:number
  lora:boolean
}

export function trainingOptions(project?:Project):TrainingOptions {
  const hybrid = project?.models.find(m=>m.hybrid_threshold != null)
  return {
    mode:hybrid ? 'hybrid' : 'basic',
    threshold:hybrid?.hybrid_threshold != null ? Number((hybrid.hybrid_threshold * 100).toPrecision(15)) : 80,
    retrieve:!!hybrid?.qwen_neighbors, neighbors:hybrid?.qwen_neighbors ?? 5, limit:hybrid?.qwen_per_route ?? 0,
    lora:!Object.keys(project?.profile.route_metadata??{}).length
  }
}

export function unavailable(project:Project, name:string) {
  return (project.qwen !== 'ready' && (name === project.qwen_name || name === project.hybrid_name)) ||
    (project.lora !== 'ready' && name === project.lora_name)
}

export function trainingRequest(project:Project, options:TrainingOptions, tuning?:Tuning) {
  if (tuning || options.mode==='basic') return { tuning, include_qwen:false, include_lora:false }
  if (project.qwen !== 'ready') throw new Error('Choose TF-IDF or wait for Qwen to be ready.')
  const hybrid = options.mode === 'hybrid'
  const threshold = options.threshold
  if (hybrid && !(threshold != null && threshold > 0 && threshold <= 100))
    throw new Error('Enter a threshold above 0 and up to 100%.')
  return {
    include_qwen:true,
    hybrid_threshold:hybrid && threshold != null ? threshold/100 : undefined,
    qwen_neighbors:options.retrieve ? options.neighbors : undefined,
    qwen_per_route:!options.retrieve && options.limit ? options.limit : undefined,
    include_lora:!hybrid && project.lora==='ready' && options.lora && !options.retrieve && !options.limit,
  }
}

export class ApiError extends Error {
  constructor(public status: number, message: string) { super(message) }
}

export async function api<T>(url: string, body?: unknown, method = body === undefined ? 'GET' : 'POST'): Promise<T> {
  const response = await fetch('/api/' + url, {
    method,
    cache: 'no-store',
    credentials: 'same-origin',
    headers: { 'X-Ariadne': '1', ...(body === undefined ? {} : { 'Content-Type': 'application/json' }) },
    body: JSON.stringify(body),
  })
  const value = await response.json().catch(() => null)
  if (!response.ok)
    throw new ApiError(response.status, value?.error || 'Request failed. Check the service and try again.')
  if (!value && url !== 'logout') throw new Error('Empty response from the local service.')
  return value as T
}

type Translate = (source:string, values?:Record<string,string|number>) => string

function unique(values: string[], label: string, t: Translate) {
  const clean = values.map(x => x.trim())
  if (clean.some(x => !x)) throw new Error(t('{label} cannot be empty.',{label}))
  if (new Set(clean).size !== values.length) throw new Error(t('{label} must be unique.',{label}))
  return clean
}

export function toDraft(p: Profile) {
  return {
    project: p.project, connection:p.connection,
    policy: p.new_classes ? {...p.new_classes, excluded:[...p.new_classes.excluded]} : defaultPolicy(),
    training_jql:p.training_jql,
    aliases:p.aliases?.map(a=>({...a})) ?? [],
    type: p.issue_type,
    limit:p.search?.limit??5,
    searchJql:p.search?.jql??'',
    raised:p.search?.raised??undefined,
    minimum:p.search?.minimum??undefined,
    template:p.search?.comment_template??'Найдены похожие заявки\n{issues}',
    features: [...p.features],
    outputs: [...p.class_fields],
    routes: Object.entries(p.routes).map(([name, fields]) => ({
      metadata:metadataDraft(p.route_metadata?.[name]),
      name, original:fields as Fields|undefined, raised:p.search?.raised_per_route?.[name], minimum:p.search?.per_route?.[name] as number|undefined, values: p.class_fields.map(key => {
        const val = fields[key]
        return { list: Array.isArray(val), items: Array.isArray(val) ? [...val] : [val] }
      }),
    })),
    rules: p.rules.map(rule => ({
      groups: [rule.when, ...(rule.any_of ?? [])].map(g => Object.entries(g).map(([field, value]) => ({field, value}))),
      minimum:rule.minimum_confidence,
      route: rule.route,
    })),
  }
}

export type Draft = ReturnType<typeof toDraft>

export function fromDraft(d: Draft, t: Translate): Profile {
  const features = unique(d.features, t('Input fields'), t)
  const outputs = unique(d.outputs, t('Output fields'), t)
  if (outputs.some(f => features.includes(f))) throw new Error('Input and output fields must be different.')
  const names = unique(d.routes.map(r => r.name), t('Route IDs'), t)
  const route_metadata=Object.fromEntries(d.routes.flatMap((r,i)=>{
    const problem=metadataProblem(r.metadata)
    if (problem) throw new Error(names[i]+' · '+t(problem))
    const data=routeMetadata(r.metadata)
    return Object.keys(data).length ? [[names[i],data]] : []
  }))
  const routes = Object.fromEntries(d.routes.map((r,i) => {
    const fields = Object.fromEntries(r.values.map(({ list,items },j) => {
      const values = unique(items, names[i] + ' / ' + outputs[j], t)
      return [outputs[j], list ? values : values[0]]
    }))
    return [names[i],fields]
  }))
  const rules = d.rules.map((r,i) => {
    if (!names.includes(r.route.trim())) throw new Error(t('Select an existing route for rule {n}.',{n:i+1}))
    const [when, ...any_of] = r.groups.map(group => {
      const fields = unique(group.map(c => c.field), t('Condition fields in rule {n}',{n:i+1}), t)
      return Object.fromEntries(group.map((c,j) => [fields[j], c.value.trim()]))
    })
    return {when, any_of:any_of.length ? any_of : undefined, minimum_confidence:r.minimum, route:r.route.trim()}
  })
  const per_route=Object.fromEntries(d.routes.flatMap((r,i)=>r.minimum==null?[]:[[names[i],r.minimum]]))
  const raised_per_route=Object.fromEntries(d.routes.flatMap((r,i)=>r.raised==null?[]:[[names[i],r.raised]]))
  const search={limit:d.limit,jql:d.searchJql.trim(),raised:d.raised,raised_per_route,minimum:d.minimum,per_route,comment_template:d.template}
  return { project: d.project, connection:d.connection, new_classes:d.policy, training_jql:d.training_jql, aliases:d.aliases.length ? d.aliases : undefined, search, issue_type: d.type.trim(), features, class_fields: outputs, routes, route_metadata:Object.keys(route_metadata).length?route_metadata:undefined, rules, write_enabled: false }
}
