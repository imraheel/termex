<script lang="ts">
  import { ui } from '../ui.svelte';
  import { workspace } from '../workspace/workspace.svelte';

  let dialog: HTMLDialogElement;
  let confirmBtn = $state<HTMLButtonElement>();

  $effect(() => {
    if (ui.confirm && !dialog.open) {
      dialog.showModal();
      confirmBtn?.focus();
    } else if (!ui.confirm && dialog.open) {
      dialog.close();
    }
  });

  function answer(ok: boolean) {
    ui.confirm?.resolve(ok);
    workspace.refocus();
  }
</script>

<dialog bind:this={dialog} onclose={() => answer(false)}>
  {#if ui.confirm}
    <h2>{ui.confirm.title}</h2>
    <p>{ui.confirm.message}</p>
    <div class="actions">
      <button class="btn" onclick={() => answer(false)}>Cancel</button>
      <button class="btn primary danger" bind:this={confirmBtn} onclick={() => answer(true)}>{ui.confirm.confirmLabel}</button>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: 360px;
    padding: 18px 20px 14px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 20px 60px #00000060;
    font-size: 13px;
  }
  dialog::backdrop {
    background: #00000040;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 14px;
  }
  p {
    margin: 0 0 16px;
    color: var(--fg-muted);
    line-height: 1.45;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
