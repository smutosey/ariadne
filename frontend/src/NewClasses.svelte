<script lang="ts">
  import { t } from './i18n'
  import type { ClassPolicy } from './workspace'
  let { policy = $bindable() }: { policy: ClassPolicy } = $props()
</script>

<div>
  <div class="columns">
    <label>{$t('New classes')}
      <select bind:value={policy.mode} onchange={()=>policy.minimum ??= 5}>
        <option value="manual">{$t('Require approval')}</option>
        <option value="next">{$t('Add on next training run')}</option>
        <option value="threshold">{$t('Add when minimum is met')}</option>
      </select>
    </label>
    {#if policy.mode==='threshold'}
      <label>{$t('Minimum matching issues per class')}
        <input type="number" min="1" max="1000000" required bind:value={policy.minimum}/>
      </label>
    {/if}
  </div>
  {#if policy.mode==='manual'}
    <p>{$t('An administrator can preview history and add classes in Profile.')}</p>
  {:else}
    <p>{$t('Standard training by an administrator or the scheduler can add classes. Excluded combinations stay out. Adding a class does not enable automatic routing.')}</p>
    {#if policy.mode==='threshold'}
      <p>{$t('Counts include matching resolved issues before the validation split.')}</p>
    {/if}
  {/if}
</div>
