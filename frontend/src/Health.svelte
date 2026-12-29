<script module lang="ts">
  export type HealthData={
    simulator:boolean,database:boolean,qwen:'ready'|'offline'|'disabled',
    jobs:{queued:number,running:number,failed:number},
    resources:{cpu_cores:number|null,memory_bytes:number|null,memory_limit_bytes:number|null}
  }
</script>
<script lang="ts">
  import { Activity } from '@lucide/svelte'
  import { t } from './i18n'
  let {data}:{data:HealthData}=$props()
  const resources=$derived(data.resources)
  const memory=(n:number|null)=>n===null?'—':(n/1048576).toFixed(1)+' MiB'
</script>
<section class="health">
  <h2><Activity/>{$t('Service health')}</h2>
  <div class="services">
    {#each [['PostgreSQL',data.database?'ready':'offline'],['Jira simulator',data.simulator?'ready':'offline'],['Qwen',data.qwen]] as [name,status]}
      <div><i class={status}></i><b>{$t(name)}</b> {$t(status)}</div>
    {/each}
  </div>
  <dl>
    <div><dt>{$t('Workspace CPU (cores)')}</dt><dd>{resources.cpu_cores?.toFixed(3)??'—'}</dd></div>
    <div><dt>{$t('Workspace memory')}</dt><dd>{memory(resources.memory_bytes)}{#if resources.memory_limit_bytes}<small> / {memory(resources.memory_limit_bytes)}</small>{/if}</dd></div>
    <div><dt>{$t('Scheduled jobs in queue')}</dt><dd>{data.jobs.queued}</dd></div>
    <div><dt>{$t('Running jobs')}</dt><dd>{data.jobs.running}</dd></div>
    <div><dt>{$t('Failed jobs in period')}</dt><dd>{data.jobs.failed}</dd></div>
  </dl>
  <p>{$t('Live workspace container sample. Other services are excluded. A dash means no reading.')}</p>
</section>

<style>
  .health { border-radius:12px; box-shadow:none; font-variant-numeric:tabular-nums }
  .services { display:flex; flex-wrap:wrap; gap:12px 28px; margin:16px 0 }
  .services div { display:flex; align-items:center; gap:8px; font-size:13px; color:var(--muted); flex-wrap:wrap }
  i { width:7px; height:7px; border-radius:50%; background:var(--control) }
  .ready { background:var(--green) }
  .offline { background:var(--danger) }
  .health dl { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(150px,100%),1fr)); gap:20px; margin:16px 0; padding-block:16px; border-block:1px solid var(--line) }
  .health dt,p { font-size:12px; color:var(--muted) }
  .health dd { margin:4px 0 0; text-align:left; overflow-wrap:normal; font-size:20px; font-weight:620; letter-spacing:-.03em }
  dd small { white-space:nowrap; font-size:12px; font-weight:500; color:var(--muted); letter-spacing:0 }
  @media(max-width:570px){
    .health dl { display:block; padding-block:8px }
    dl div { display:flex; flex-wrap:wrap; justify-content:space-between; align-items:baseline; gap:10px; padding-block:5px }
    .health dd { font-size:16px; text-align:right; margin:0 }
    .services { display:grid }
  }
</style>
