<script lang="ts">
  import {ChevronDown} from '@lucide/svelte'
  import {t} from './i18n'
  let {tab}:{tab:string}=$props()
  let expanded=$state(false)
  const guides:Record<string,string[]> = {
    "Check issue": [
      "Enter an issue key from this project.",
      "Check the proposed fields and similar issues.",
      "A preview leaves the issue unchanged. If the route is unclear, ask the responsible team."
    ],
    "Duty desk": [
      "Pick an open issue and read the request.",
      "Compare the suggested route with similar cases. Choose a different route if needed.",
      "Review the affected fields before confirming. If dispatch is disabled, ask an administrator to check routing."
    ],
    "Processing": [
      "Filter by status and find the issue key.",
      "Expand the row to inspect the last processing attempt.",
      "Resolve the cause of an error before requesting a retry from an administrator."
    ],
    "Review": [
      "Find the issue and check its first prediction.",
      "Suggest the route that should have been chosen.",
      "Follow the decision in the history. Feedback changes future training data, not the issue in Jira."
    ],
    "Analytics": [
      "Select a period by arrival date.",
      "Compare coverage with accuracy on confirmed cases. Check how many decisions were confirmed.",
      "Use the breakdown by model and route to find where suggestions go wrong."
    ],
    "Audit": [
      "Choose an event category and dates in UTC.",
      "Apply filters and expand an event to see who changed what.",
      "Export the filtered events as JSON if you need a copy."
    ],
    "Jira simulator": [
      "Create a synthetic issue with a realistic summary and description.",
      "Check the suggested route and compare it with your expected result.",
      "Inspect recent events to see which changes reached the simulator."
    ]
  }
</script>

{#if guides[tab]}
  <button type="button" class="link" aria-expanded={expanded} onclick={()=>expanded=!expanded}>
    {$t('How to use this page')}<ChevronDown size={15}/>
  </button>
  {#if expanded}
    <ol class="guide">
      {#each guides[tab] as step,i}
        <li><span class="step-number" aria-hidden="true">{i+1}</span><span class="instruction">{$t(step)}</span></li>
      {/each}
    </ol>
  {/if}
{/if}

<style>
  button[aria-expanded=true] :global(svg) { transform:rotate(180deg) }
  .guide {
    container-type:inline-size;
    list-style:none; display:grid; grid-template-columns:repeat(3,minmax(0,1fr));
    gap:14px 24px; padding:16px 0; margin:6px 0 0;
    border-block:1px solid var(--line);
  }
  li { display:flex; align-items:flex-start; gap:10px; font-size:13px; line-height:1.55 }
  .instruction { padding-block:3px; min-width:0 }
  @container (max-width:760px) {
    li { grid-column:1 / -1 }
  }
</style>
