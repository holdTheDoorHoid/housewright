<script lang="ts" module>
  import type { NotifyService } from '../lib/api';

  export interface Field {
    key: string;
    label: string;
    secret?: boolean;
    optional?: boolean;
    placeholder?: string;
  }

  /** Each service: its fields, where to find them, and who reads what is sent (D-345, D-348). */
  export const SERVICES: {
    key: NotifyService;
    name: string;
    who: string;
    help: string;
    fields: Field[];
  }[] = [
    {
      key: 'ntfy',
      name: 'ntfy',
      who: 'the ntfy server (ntfy.sh, or your own) and anyone who knows the topic name',
      help: 'Install the ntfy app and subscribe to a topic. On ntfy.sh anyone who knows the topic name can read it, so pick a long, random name. Leave the server as it is, or put your own server’s address. An access token is only needed if your server asks for one (Account › Access tokens).',
      fields: [
        { key: 'server', label: 'Server', optional: true, placeholder: 'https://ntfy.sh' },
        { key: 'topic', label: 'Topic name', placeholder: 'house_jobs_k39fq2v8m1' },
        { key: 'token', label: 'Access token', secret: true, optional: true },
      ],
    },
    {
      key: 'gotify',
      name: 'Gotify',
      who: 'your Gotify server',
      help: 'On your Gotify server: Apps › Create application, then copy its token. The server address is the one you open Gotify at.',
      fields: [
        { key: 'server', label: 'Server', placeholder: 'https://gotify.example.org' },
        { key: 'token', label: 'App token', secret: true },
      ],
    },
    {
      key: 'telegram',
      name: 'Telegram',
      who: 'Telegram',
      help: 'In Telegram, message @BotFather, send /newbot, and copy the token it gives you. Then send your new bot a message, so it may write to you. Your chat id is a number: @userinfobot tells you yours. For a group, add the bot to the group; a group’s id starts with -.',
      fields: [
        { key: 'bot_token', label: 'Bot token', secret: true, placeholder: '123456789:AAE…' },
        { key: 'chat_id', label: 'Chat id', placeholder: '123456789' },
      ],
    },
    {
      key: 'discord',
      name: 'Discord',
      who: 'Discord, and everyone in that channel',
      help: 'In Discord: Edit Channel › Integrations › Webhooks › New Webhook, then Copy Webhook URL. Anyone with this link can post in the channel, so keep it to yourself.',
      fields: [{ key: 'webhook_url', label: 'Webhook link', secret: true, placeholder: 'https://discord.com/api/webhooks/…' }],
    },
    {
      key: 'slack',
      name: 'Slack',
      who: 'Slack, and everyone in that channel',
      help: 'At api.slack.com/apps: Create New App for your workspace, turn on Incoming Webhooks, choose Add New Webhook, pick the channel, and copy the Webhook URL.',
      fields: [{ key: 'webhook_url', label: 'Webhook link', secret: true, placeholder: 'https://hooks.slack.com/services/…' }],
    },
    {
      key: 'matrix',
      name: 'Matrix',
      who: 'the Matrix homeserver(s), and everyone in that room',
      help: 'Best with a separate account for Housewright, invited to the room. Homeserver: the address of that account’s server. Access token: in Element, Settings › Help & About › Advanced. Room id: Room settings › Advanced (it starts with !).',
      fields: [
        { key: 'homeserver', label: 'Homeserver', placeholder: 'https://matrix.org' },
        { key: 'access_token', label: 'Access token', secret: true },
        { key: 'room_id', label: 'Room id', placeholder: '!abc123:matrix.org' },
      ],
    },
    {
      key: 'pushover',
      name: 'Pushover',
      who: 'Pushover',
      help: 'Your user key is at the top of pushover.net once you sign in. For the app token, choose Create an Application/API Token there.',
      fields: [
        { key: 'user_key', label: 'User key', secret: true },
        { key: 'app_token', label: 'App token', secret: true },
      ],
    },
    {
      key: 'webhook',
      name: 'Webhook (n8n, Node-RED and others)',
      who: 'whatever runs at that address',
      help: 'Housewright sends a POST with JSON: source, version, kind (due, follow_up, rescheduled, notice or test), title, message, at and key (the same for a repeat). A token, if you give one, goes as “Authorization: Bearer”. Plain http:// works only for an address on your own network.',
      fields: [
        { key: 'url', label: 'Address', secret: true, placeholder: 'https://n8n.example.org/webhook/…' },
        { key: 'token', label: 'Token', secret: true, optional: true },
      ],
    },
  ];
</script>

<script lang="ts">
  import { call } from '../lib/api';
  import type { NotifyOverview, NotifyChannelOut } from '../lib/api';
  import { toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { when } from '../lib/format';

  let overview = $state<NotifyOverview | null>(null);
  let failed = $state(false);

  async function load() {
    try {
      overview = await call('notify_channels');
      failed = false;
    } catch {
      failed = true;
    }
  }
  load();

  // The form: a new channel (id null) or an edit.
  let editing = $state<NotifyChannelOut | 'new' | null>(null);
  let service = $state<NotifyService>('ntfy');
  let label = $state('');
  let noDetails = $state(false);
  let paused = $state(false);
  let sender = $state('');
  let values = $state<Record<string, string>>({});
  let newDetails = $state(true);
  let warnings = $state<string[]>([]);
  let busy = $state(false);

  const spec = $derived(SERVICES.find((s) => s.key === service)!);
  const original = $derived(editing && editing !== 'new' ? editing : null);
  const senderChanged = $derived(!!original && sender !== original.sender);
  const needDetails = $derived(!original || newDetails || senderChanged);

  function startNew() {
    editing = 'new';
    service = 'ntfy';
    label = '';
    // D-296: a phone that hides details on its lock screen starts with none.
    noDetails = overview?.lock_screen_hidden ?? false;
    paused = false;
    sender = overview?.senders[0]?.id ?? '';
    values = {};
    newDetails = true;
    warnings = [];
  }

  function startEdit(c: NotifyChannelOut) {
    editing = c;
    service = c.service;
    label = c.label;
    noDetails = c.no_details;
    paused = c.paused;
    sender = overview?.senders.some((s) => s.id === c.sender) ? c.sender : (overview?.senders[0]?.id ?? '');
    values = {};
    newDetails = !c.has_details || !c.sender_known;
    warnings = [];
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const settings: Record<string, string> = { service };
      for (const f of spec.fields) {
        const v = (values[f.key] ?? '').trim();
        if (v) settings[f.key] = v;
      }
      const r = await call('notify_save', {
        id: original?.id,
        label,
        no_details: noDetails,
        paused,
        sender,
        settings: needDetails ? (settings as { service: NotifyService } & Record<string, string>) : undefined,
      });
      values = {};
      warnings = r.warnings;
      editing = null;
      await load();
      toast({ text: r.warnings.length ? `Saved, with a warning: ${r.warnings[0]}` : 'Saved. Send a test to check it works.' }, 6000);
    } catch (err) {
      toast({ text: errorText(err) });
    } finally {
      busy = false;
    }
  }

  async function test(c: NotifyChannelOut) {
    try {
      await call('notify_test', { id: c.id });
      await load();
      toast({ text: `${c.sender_name} sends the test within a minute or two, once it has synced. The result shows here.` }, 6000);
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function remove(c: NotifyChannelOut) {
    if (!confirm(`Stop sending reminders to “${c.label}”?`)) return;
    try {
      await call('notify_remove', { id: c.id });
      await load();
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  // D-363: a bridge too old to send is not offered, and the screen says why.
  const UPDATE_BRIDGE = 'Update the Home Assistant bridge to send reminders to other apps.';
  const oldSenders = $derived(overview?.old_senders ?? []);

  function line(c: NotifyChannelOut): string {
    if (c.paused) return 'Paused.';
    if (!c.sender_known) return 'The device that sent these has left the household. Choose another and enter the details again.';
    if (c.sender_revoked)
      return `${c.sender_name} is no longer this household’s Home Assistant bridge, so these are not sent. Choose the bridge and enter the details again.`;
    if (oldSenders.some((s) => s.id === c.sender)) return `${c.sender_name} cannot send these. ${UPDATE_BRIDGE}`;
    if (c.status?.problem) return c.status.problem;
    if (c.status?.last_sent) return `Working. Last sent ${when(c.status.last_sent)}.`;
    return `Waiting for ${c.sender_name} to pick this up (it must be on and synced).`;
  }
</script>

<div class="card" data-testid="also-send">
  <h3 id="also-h">Also send to…</h3>
  {#if failed}
    <p class="muted small">This version of the app cannot send reminders to other apps.</p>
  {:else if overview}
    <p class="muted small">
      Send your reminders to an app you already use as well: ntfy, Gotify, Telegram, Discord, Slack, Matrix,
      Pushover, or any webhook. The same reminders as here, at the same times: one when a job is due, at most one
      follow-up, your weekly list, never in your quiet hours.
    </p>
    {#if !overview.sync_on}
      <p class="small">Turn on sync first. These messages are sent by an always-on device in your household, not by this one.</p>
    {:else if overview.senders.length === 0 && oldSenders.length > 0}
      <p class="small" data-testid="old-sender">
        {oldSenders.map((s) => s.name).join(', ')} cannot send reminders to other apps yet. {UPDATE_BRIDGE}
      </p>
    {:else if overview.senders.length === 0}
      <p class="small" data-testid="no-sender">
        This needs an always-on Housewright device to send them: the Home Assistant bridge. Add it under
        Sync › Add a device › Home Assistant. It can run on any computer that stays on, with or without Home Assistant.
      </p>
    {/if}

    {#each overview.channels as c (c.id)}
      <div class="channel" data-testid="channel">
        <p>
          <strong>{c.label}</strong> <span class="muted small">{c.service_name}</span>
          {#if c.no_details}<span class="pill">No details</span>{/if}
        </p>
        {#if c.person_name}<p class="muted small">{c.person_name}’s reminders. Set up by {c.set_up_by}.</p>{/if}
        <p class="small" class:attention={!!c.status?.problem || !c.sender_known || !!c.sender_revoked}>{line(c)}</p>
        <p class="muted small">
          {#if c.this_device_sends}Sent from this device. Keep it on and online.
          {:else}Sent by {c.sender_name}, not by this device. It must be on and online; a reminder it misses by more
            than six hours is skipped (it is still here and in your weekly list).{/if}
        </p>
        {#if c.test_waiting}
          <p class="small">Test asked for. Waiting for {c.sender_name}…</p>
        {:else if c.test}
          <p class="small" class:attention={!c.test.ok}>Test, {when(c.test.at)}: {c.test.words}</p>
        {/if}
        <div class="row">
          <button type="button" onclick={() => test(c)} disabled={c.paused || !c.sender_known || !!c.sender_revoked}>Send a test</button>
          <button type="button" onclick={() => startEdit(c)}>Change</button>
          <button type="button" onclick={() => remove(c)}>Remove</button>
        </div>
      </div>
    {/each}

    {#if overview.sync_on && overview.senders.length > 0 && editing === null}
      <p><button type="button" onclick={startNew}>Add an app</button></p>
    {/if}

    {#if editing !== null}
      <form onsubmit={save} aria-labelledby="also-h">
        {#if !original}
          <label for="ns">Send to</label>
          <select id="ns" bind:value={service} onchange={() => (values = {})}>
            {#each SERVICES as s (s.key)}<option value={s.key}>{s.name}</option>{/each}
          </select>
        {:else}
          <p class="small">{original.service_name}</p>
        {/if}
        <label for="nl">Name it</label>
        <input id="nl" bind:value={label} maxlength="60" placeholder="Family Discord" required />

        <p class="warn small" data-testid="privacy-warning">
          What is sent here is read by {spec.who}. With details, that includes the names of your jobs, your things and
          your rooms. Things you marked private are never named. Housewright cannot take back what was sent.
        </p>
        <fieldset>
          <legend class="small">What to send</legend>
          <label class="check"><input type="radio" name="detail" checked={!noDetails} onchange={() => (noDetails = false)} /> The job, the thing and where it is</label>
          <label class="check"><input type="radio" name="detail" checked={noDetails} onchange={() => (noDetails = true)} data-testid="no-details" /> No details: “A Housewright job is due”</label>
        </fieldset>
        {#if overview.lock_screen_hidden}
          <p class="muted small">
            This phone hides reminder details on its lock screen. That is for this phone only: messages sent here
            follow the choice above.
          </p>
        {/if}

        {#if overview.senders.length > 1}
          <label for="nd">Sent by</label>
          <select id="nd" bind:value={sender}>
            {#each overview.senders as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
          </select>
        {:else}
          <p class="small">Sent by {overview.senders[0]?.name}.</p>
        {/if}
        {#if oldSenders.length > 0}
          <p class="muted small" data-testid="old-sender-note">
            Not offered: {oldSenders.map((s) => s.name).join(', ')}. {UPDATE_BRIDGE}
          </p>
        {/if}
        <p class="muted small">
          Only this device sends them, never two. It must be on and online. The details below are locked so that
          only it can read them; this phone and the sync server cannot.
        </p>

        {#if original && !senderChanged}
          <label class="check"><input type="checkbox" bind:checked={newDetails} /> Enter the details again</label>
        {/if}
        {#if needDetails}
          <p class="muted small">{spec.help}</p>
          {#each spec.fields as f (f.key)}
            <label for={`nf-${f.key}`}>{f.label}{f.optional ? ' (if needed)' : ''}</label>
            <input
              id={`nf-${f.key}`}
              type={f.secret ? 'password' : 'text'}
              autocomplete="off"
              spellcheck="false"
              placeholder={f.placeholder ?? ''}
              required={!f.optional}
              value={values[f.key] ?? ''}
              oninput={(e) => (values = { ...values, [f.key]: (e.currentTarget as HTMLInputElement).value })}
            />
          {/each}
        {/if}
        {#if original}
          <label class="check"><input type="checkbox" bind:checked={paused} /> Paused</label>
        {/if}
        <div class="row">
          <button class="primary" type="submit" disabled={busy}>Save</button>
          <button type="button" onclick={() => (editing = null)}>Cancel</button>
        </div>
      </form>
    {/if}
    {#each warnings as w (w)}<p class="warn small">{w}</p>{/each}
  {/if}
</div>

<style>
  .channel {
    border-top: 1px solid var(--control-line);
    padding-top: 0.5rem;
    margin-top: 0.5rem;
  }
  .attention {
    font-weight: 600;
  }
  .warn {
    border-left: 3px solid var(--accent);
    padding-left: 0.5rem;
  }
  .check {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    min-height: var(--tap);
  }
  .check input {
    width: 1.4rem;
    min-height: 1.4rem;
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0.5rem 0;
  }
  form {
    margin-top: 0.75rem;
  }
</style>
