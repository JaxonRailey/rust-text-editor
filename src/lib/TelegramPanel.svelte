<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { telegramConnect, telegramDisconnect, type TelegramStatus } from "./api";
  import { prefs } from "./settings.svelte";

  let { status }: { status: TelegramStatus } = $props();

  let token = $state("");
  let error = $state("");
  let busy = $state(false);

  const labels = {
    off: "Non collegato",
    connecting: "Connessione in corso…",
    pairing: "In attesa di abbinamento",
    connected: "Connesso",
    error: "Non connesso",
  };

  async function run(action: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await action();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  function connect(event: SubmitEvent) {
    event.preventDefault();
    void run(async () => {
      await telegramConnect(token);
      token = "";
    });
  }
</script>

<div class="telegram">
  <p class="state" data-state={status.state} role="status">
    <span class="dot"></span>
    {labels[status.state]}{status.bot ? ` · @${status.bot}` : ""}
  </p>

  {#if status.state === "error"}
    <p class="error">{status.message}<CopyButton text={status.message ?? ""} /></p>
  {/if}

  {#if status.state === "pairing"}
    <p>Apri su Telegram il bot <strong>@{status.bot}</strong> e inviagli:</p>
    <code class="code">/start {status.code}</code>
    <p class="muted">Il codice vale 10 minuti e si usa una volta sola.</p>
  {:else if status.state === "connected"}
    <p>La chat abbinata può comandare il progetto aperto. Scrivi <code>/aiuto</code> al bot.</p>
  {/if}

  {#if status.state === "off" || status.state === "error"}
    <form onsubmit={connect}>
      <label>
        Token del bot
        <input type="password" bind:value={token} autocomplete="off" spellcheck="false" />
      </label>
      <button class="btn primary" disabled={busy || !token.trim()}>Collega</button>
    </form>
    <p class="muted">Crea il bot con <strong>@BotFather</strong> (comando /newbot) e incolla qui il token.</p>
  {/if}

  {#if error}<p class="error">{error}<CopyButton text={error} /></p>{/if}

  {#if status.state !== "off"}
    <button class="btn" disabled={busy} onclick={() => run(telegramDisconnect)}>Rimuovi il bot</button>
  {/if}

  <p class="warning">
    La chat abbinata può modificare i file{prefs.telegramRun ? " ed eseguire comandi" : ""} su questo PC. Proteggi il tuo account
    Telegram. Il controllo funziona solo con l'IDE aperto.
  </p>
</div>

<style>
  .telegram {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
    padding: 12px;
    font-size: 12.5px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
  }
  form,
  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  input {
    min-width: 0;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 600;
  }
  .dot {
    flex-shrink: 0;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--muted);
  }
  [data-state="connecting"] .dot,
  [data-state="pairing"] .dot {
    background: #f3cd72;
  }
  [data-state="connected"] .dot {
    background: #6cc08f;
  }
  [data-state="error"] .dot {
    background: #ef7477;
  }
  .code {
    padding: 8px;
    border: 1px solid var(--line-2);
    border-radius: var(--radius);
    font-size: 14px;
    text-align: center;
    user-select: all;
  }
  .error {
    color: #ef7477;
  }
  .warning {
    border-top: 1px solid var(--line);
    padding-top: 10px;
    color: var(--muted);
  }
</style>
