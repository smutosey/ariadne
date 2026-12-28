<script lang="ts">
  import { t } from './i18n'
  import { onMount } from 'svelte'
  import { Inbox, RefreshCw, ArrowUpRight } from '@lucide/svelte'
  import { api, ApiError } from './workspace'

  type Entry = {
    issue: string
    decision: string | null
    route: string | null
    reason: string | null
    revision: number | null
  }

  let { path, revision, disabled, open, expired, selected }: {
    path: string
    selected?: string
    revision: number
    disabled: boolean
    open: (id: string) => void
    expired: () => void
  } = $props()

  let entries = $state<Entry[]>([])
  let loading = $state(false)
  let error = $state('')
  let mounted = false
  let filter = $state('all')
  const visible = $derived(entries.filter(e => filter === 'all' || (e.decision ?? 'pending') === filter))

  async function refresh() {
    if (loading) return
    loading = true
    error = ''
    try {
      const response = await api<{items:Entry[]}>(path + '/inbox')
      entries = response.items
    } catch (e) {
      entries = []
      if (mounted && e instanceof ApiError && e.status === 401) expired()
      else error = e instanceof Error ? e.message : 'Cannot load incoming issues.'
    } finally { loading = false }
  }
  onMount(() => {
    mounted = true
    void refresh()
    return () => { mounted = false }
  })
</script>

<section class="inbox">
  <div class="row">
    <h2><Inbox/>{$t("Incoming issues")}{#if entries.length}<span class="count">{visible.length}{#if filter!=='all'} / {entries.length}{/if}</span>{/if}</h2>
    <div class="filters">
      <select aria-label={$t('Filter incoming issues')} bind:value={filter}>
        <option value="all">{$t("All decisions")}</option>
        <option value="suggest">{$t("Suggested")}</option>
        <option value="review">{$t("Human review")}</option>
        <option value="pending">{$t("Pending")}</option>
      </select>
      <button class="link" disabled={loading || disabled} onclick={refresh}><RefreshCw size={15}/>{loading ? $t('Loading…') : $t('Refresh')}</button>
    </div>
  </div>
  <p>{$t("Select an issue to compare its original result with the current profile.")}</p>
  {#if error}
    <div role="alert">{$t(error)}</div>
  {:else if !entries.length}
    <div class="no-match" role="status">{loading ? $t('Loading issues…') : $t('New issues appear here after intake. Refresh to check for arrivals.')}</div>
  {:else}
    <div aria-busy={loading}>
      <div class="labels" aria-hidden="true">
        <span>{$t("Issue")}</span><span>{$t("First decision")}</span><span>{$t("Reason")}</span><span>{$t("Profile")}</span>
      </div>
      {#each visible as item}
        <div class={['entry',{current:selected === item.issue}]}>
          <button type="button" class="link" aria-current={selected === item.issue} disabled={disabled} onclick={() => open(item.issue)}>
            {item.issue}<ArrowUpRight size={14}/>
          </button>
          <div class="status">
            {#if item.decision === null}
              <span class="badge pending">{$t("Pending")}</span>
            {:else if item.decision === 'review'}
              <span class="badge review">{$t("Human review")}</span>
            {:else}
              <span class="badge">{item.route || item.decision}</span>
            {/if}
          </div>
          <span class="why">{$t(item.reason?.replaceAll('_',' ') || '—')}</span>
          {#if item.revision !== null}
            <span class="version">{$t("Revision")} {item.revision}{item.revision < revision ? ' · ' + $t('Earlier') : ''}</span>
          {/if}
        </div>
      {:else}
        <div class="no-match" role="status">{$t("No issues match this filter.")}
          <button type="button" class="link" onclick={()=>filter='all'}>{$t('Clear filters')}</button>
        </div>
      {/each}
    </div>
  {/if}
</section>
<style>
  .inbox { margin-top:18px; container-type:inline-size }
  .count { color:var(--muted); font-size:12px; border-radius:6px; background:var(--paper); padding:3px 8px }
  .filters { display:flex; gap:10px; align-items:center; min-width:0 }
  .filters button { flex:none; white-space:nowrap }
  .filters select { width:auto; font-size:13px; padding:6px; margin:0; height:36px }
  .entry,.labels { display:grid; grid-template-columns:1fr 1.3fr 2fr 1fr; gap:10px; align-items:center; padding:6px 10px; font-size:13px; overflow-wrap:anywhere }
  .entry>*,.badge { min-width:0; max-width:100% }
  .labels { font-weight:570; color:var(--muted); font-size:12px; border-bottom:1px solid var(--line); padding-block:8px }
  .labels span:last-child,.version { justify-self:end }
  .entry + .entry { border-top:1px solid var(--line) }
  .entry:hover,.entry:focus-within { background:var(--paper) }
  .entry.current { background:var(--selected); box-shadow:inset 3px 0 var(--accent) }
  .entry button { justify-self:start; text-align:left; font:600 13px var(--mono); color:var(--ink) }
  .entry button :global(svg) { color:var(--muted) }
  .version { color:var(--muted) }
  .why:first-letter { text-transform:uppercase }
  .pending { background:var(--disabled); color:var(--muted) }
  .no-match { display:flex; flex-wrap:wrap; align-items:center; gap:8px; padding:16px 0; border-top:1px solid var(--line); color:var(--muted); font-size:13px }
  @container(max-width:660px) {
    .labels { display:none }
    .entry { grid-template-columns:1fr 1fr; gap:4px 10px; padding:10px }
    .status { text-align:right }
    .version { font-size:12px; text-align:right }
    .filters { justify-content:space-between; width:100%; gap:8px; flex-wrap:wrap }
    .filters select { flex:1 1 144px; min-width:0; max-width:100% }
    .entry button,.filters button,.filters select { min-height:44px }
  }
  .entry button:focus-visible { outline:2px solid var(--accent); outline-offset:2px }
  .version { font-size:12px; font-variant-numeric:tabular-nums }
  @container(max-width:370px){
    .entry { padding-inline:6px }
    .entry .why,.entry .version { grid-column:1/-1; justify-self:start; text-align:left }
    .entry .why { font-size:12px }
    .badge { white-space:normal; text-align:left }
  }
</style>
