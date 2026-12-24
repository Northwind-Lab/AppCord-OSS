<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import mark from "./assets/appcord-mark.svg";
  import AppIcon from "./AppIcon.svelte";

  type Behavior = "auto" | "always" | "disabled" | "game" | "native_rpc";
  type PresenceMode = "automatic" | "custom";
  type CustomButton = { label: string; url: string };
  type CustomPresence = {
    details: string; state: string; icon: string | null; showTimer: boolean;
    applicationId: string | null; activityName: string;
    activityType: "playing" | "listening" | "watching" | "competing";
    displayType: "name" | "state" | "details";
    detailsUrl: string | null; stateUrl: string | null;
    largeText: string; largeUrl: string | null;
    smallIcon: string | null; smallText: string; smallUrl: string | null;
    partyCurrent: number | null; partyMax: number | null;
    timestampMode: "off" | "since_session" | "since_connection" | "since_app_start" | "since_update" | "custom";
    customStartAt: number | null; customEndAt: number | null;
    buttons: CustomButton[];
  };
  type CustomPreset = { name: string; presence: CustomPresence };
  type SeenApp = { id: string; name: string; likelyGame: boolean; behavior: Behavior; decision: string; icon?: string | null; iconSetting?: string | null };
  type IconCatalogue = { ready: boolean; refreshing: boolean; matchedApps: number; lastUpdated: number | null; error: string | null };
  type Snapshot = {
    connected: boolean; published: boolean; paused: boolean; currentName: string | null; currentDetail: string; currentIcon: string | null; iconCatalogue: IconCatalogue;
    mode: PresenceMode; customPresence: CustomPresence; customPresets: CustomPreset[];
    settings: { enabled: boolean; onlineIcons: boolean; ignoreGames: boolean; ignoreNativeRpc: boolean; backgroundEfficiency: boolean; delaySeconds: number; desktopInactivitySeconds: number };
    apps: SeenApp[];
  };

  const defaultCustom: CustomPresence = {
    details: "More of you, online.", state: "Active on desktop", icon: null, showTimer: false,
    applicationId: null, activityName: "AppCord", activityType: "playing", displayType: "name",
    detailsUrl: null, stateUrl: null, largeText: "", largeUrl: null,
    smallIcon: null, smallText: "", smallUrl: null,
    partyCurrent: null, partyMax: null, timestampMode: "off",
    customStartAt: null, customEndAt: null, buttons: []
  };
  let section: "home" | "custom" | "applications" | "rules" | "appearance" | "about" = "home";
  let appVersion = "";
  let snapshot: Snapshot = {
    connected: false, published: false, paused: false, currentName: null, currentDetail: "Active on Desktop", currentIcon: null,
    iconCatalogue: { ready: false, refreshing: false, matchedApps: 0, lastUpdated: null, error: null },
    mode: "automatic", customPresence: { ...defaultCustom }, customPresets: [],
    settings: { enabled: false, onlineIcons: false, ignoreGames: true, ignoreNativeRpc: true, backgroundEfficiency: true, delaySeconds: 5, desktopInactivitySeconds: 15 },
    apps: []
  };
  let switchDelayDraft = 5;
  let switchDelayEditing = false;
  let switchDelaySaving = false;
  let desktopTimeoutDraft = 15;
  let desktopTimeoutEditing = false;
  let desktopTimeoutSaving = false;
  let error = "";
  let search = "";
  let appFilter: "all" | "allowed" | "ignored" | "custom" = "all";
  let timer: number | undefined;
  let editingIconFor: string | null = null;
  let editingNameFor: string | null = null;
  let nameDraft = "";
  let iconInput = "";
  type IconChoice = { name: string; url: string };
  let iconSearch = "";
  let iconChoices: IconChoice[] = [];
  let iconSearching = false;
  let customDraft: CustomPresence = { ...defaultCustom };
  let customLoaded = false;
  let customDirty = false;
  let presetName = "";
  let customNotice = "";
  type DiscordArtAsset = { id: string; name: string; type?: number | null };
  let discordArtAssets: DiscordArtAsset[] = [];
  let discordArtAppId = "";
  let discordAssetsLoading = false;
  let discordAssetsError = "";
  let discordAssetsLoaded = false;
  const APP_CORD_DISCORD_ID = "1551866341076762774";
  $: artApplicationId = (customDraft.applicationId || APP_CORD_DISCORD_ID).trim();
  $: if (artApplicationId !== discordArtAppId) {
    discordArtAssets = [];
    discordAssetsLoaded = false;
    discordAssetsError = "";
  }
  type StartupStatus = { available: boolean; enabled: boolean };
  let startup: StartupStatus | null = null;
  let updatingStartup = false;
  type WebRemoteStatus = {
    enabled: boolean; port: number; remoteModeEnabled: boolean; authEnabled: boolean;
    lanModeEnabled: boolean; selectedTailscaleAddress: string | null;
    selectedLanAddress: string | null; running: boolean; url: string | null;
    pairingCode: string | null; error: string | null;
  };
  let webRemote: WebRemoteStatus | null = null;
  let webRemotePort = 37421;
  let webRemoteLanAddress = "";
  let updatingWebRemote = false;

  function localTimestamp(epoch: number | null): string {
    if (epoch === null) return "";
    const date = new Date(epoch * 1000);
    if (Number.isNaN(date.getTime())) return "";
    const local = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
    return local.toISOString().slice(0,16);
  }
  function readTimestamp(value: string): number | null {
    if (!value) return null;
    const epoch = Math.floor(new Date(value).getTime() / 1000);
    return Number.isFinite(epoch) ? epoch : null;
  }
  function optionalString(value: string): string | null {
    return value.trim() || null;
  }
  function changeButton(index: number, part: "label" | "url", value: string) {
    customDraft = { ...customDraft,
      buttons: customDraft.buttons.map((button,i) => i === index ? { ...button, [part]: value } : button)
    };
    customDirty = true;
  }

  async function loadStartup() {
    try { startup = await invoke<StartupStatus>("get_startup_status"); }
    catch (e) { error = String(e); }
  }

  async function toggleStartup() {
    if (!startup?.available || updatingStartup) return;
    updatingStartup = true;
    try {
      startup = await invoke<StartupStatus>("set_startup_enabled", { enabled: !startup.enabled });
      error = "";
    } catch (e) {
      error = String(e);
    } finally {
      updatingStartup = false;
    }
  }

  async function loadWebRemote() {
    try {
      webRemote = await invoke<WebRemoteStatus>("get_web_remote_status");
      webRemotePort = webRemote.port;
      webRemoteLanAddress = webRemote.selectedLanAddress ?? "";
    } catch (e) { error = String(e); }
  }

  async function updateWebRemote(
    enabled = webRemote?.enabled ?? false,
    remoteModeEnabled = webRemote?.remoteModeEnabled ?? false,
    lanModeEnabled = webRemote?.lanModeEnabled ?? false
  ) {
    if (updatingWebRemote) return;
    updatingWebRemote = true;
    try {
      webRemote = await invoke<WebRemoteStatus>("update_web_remote_settings", {
        settings: {
          enabled,
          port: webRemotePort,
          remoteModeEnabled,
          lanModeEnabled,
          authEnabled: true,
          selectedTailscaleAddress: webRemote?.selectedTailscaleAddress ?? null,
          selectedLanAddress: optionalString(webRemoteLanAddress)
        }
      });
      webRemotePort = webRemote.port;
      error = "";
    } catch (e) {
      error = String(e);
      if (webRemote) {
        webRemotePort = webRemote.port;
        webRemoteLanAddress = webRemote.selectedLanAddress ?? "";
      }
    } finally {
      updatingWebRemote = false;
    }
  }

  async function refresh() {
    try {
      snapshot = await invoke<Snapshot>("get_snapshot");
      if (!switchDelayEditing) switchDelayDraft = snapshot.settings.delaySeconds;
      if (!desktopTimeoutEditing) desktopTimeoutDraft = snapshot.settings.desktopInactivitySeconds;
      if (!customLoaded || !customDirty) {
        customDraft = { ...defaultCustom, ...snapshot.customPresence };
        customLoaded = true;
      }
      error = "";
    }
    catch (e) { error = String(e); }
  }
  async function patchSettings(patch: Record<string, boolean | number>) {
    try { snapshot = await invoke<Snapshot>("update_settings", { patch }); }
    catch (e) { error = String(e); }
  }
  async function commitSwitchDelay() {
    if (switchDelaySaving || !switchDelayEditing) return;
    switchDelaySaving = true;
    try {
      snapshot = await invoke<Snapshot>("update_settings", {
        patch: { delaySeconds: switchDelayDraft }
      });
      switchDelayDraft = snapshot.settings.delaySeconds;
      error = "";
    } catch (e) {
      error = String(e);
      switchDelayDraft = snapshot.settings.delaySeconds;
    } finally {
      switchDelaySaving = false;
      switchDelayEditing = false;
    }
  }

  async function commitDesktopTimeout() {
    if (desktopTimeoutSaving || !desktopTimeoutEditing) return;
    desktopTimeoutSaving = true;
    try {
      snapshot = await invoke<Snapshot>("update_settings", {
        patch: { desktopInactivitySeconds: desktopTimeoutDraft }
      });
      desktopTimeoutDraft = snapshot.settings.desktopInactivitySeconds;
      error = "";
    } catch (e) {
      error = String(e);
      desktopTimeoutDraft = snapshot.settings.desktopInactivitySeconds;
    } finally {
      desktopTimeoutSaving = false;
      desktopTimeoutEditing = false;
    }
  }

  async function setMode(mode: PresenceMode | "paused") {
    try {
      if (mode === "paused") {
        snapshot = await invoke<Snapshot>("set_paused", { paused: true });
      } else {
        snapshot = await invoke<Snapshot>("set_presence_mode", { mode });
      }
      error = "";
    } catch (e) { error = String(e); }
  }

  async function saveCustom() {
    try {
      snapshot = await invoke<Snapshot>("save_custom_presence", { presence: customDraft });
      customDraft = { ...defaultCustom, ...snapshot.customPresence };
      customDirty = false;
      customNotice = "Your custom activity is saved and selected.";
      error = "";
    } catch (e) { error = String(e); }
  }

  async function storePreset() {
    try {
      const updated = await invoke<Snapshot>("save_custom_presence", { presence: customDraft });
      snapshot = await invoke<Snapshot>("save_custom_preset", { name: presetName });
      customDraft = { ...updated.customPresence };
      customDirty = false;
      customNotice = "Preset saved locally.";
      presetName = "";
      error = "";
    } catch (e) { error = String(e); }
  }

  async function usePreset(name: string) {
    try {
      snapshot = await invoke<Snapshot>("apply_custom_preset", { name });
      customDraft = { ...defaultCustom, ...snapshot.customPresence };
      customDirty = false;
      customNotice = 'Now using "' + name + '".';
      error = "";
    } catch (e) { error = String(e); }
  }

  async function deletePreset(name: string) {
    try {
      snapshot = await invoke<Snapshot>("delete_custom_preset", { name });
      customNotice = 'Deleted "' + name + '". Your current presence is unchanged.';
      error = "";
    } catch (e) { error = String(e); }
  }

  async function togglePause() {
    // The first action on a fresh installation must explicitly opt in.
    if (!snapshot.settings.enabled) {
      await patchSettings({ enabled: true });
      return;
    }
    try { snapshot = await invoke<Snapshot>("set_paused", { paused: !snapshot.paused }); }
    catch (e) { error = String(e); }
  }
  async function setBehavior(id: string, behavior: Behavior) {
    try { snapshot = await invoke<Snapshot>("set_app_behavior", { id, behavior }); }
    catch (e) { error = String(e); }
  }
  async function updateAppName(id: string, name: string) {
    try {
      snapshot = await invoke<Snapshot>("set_app_name", { id, name });
      editingNameFor = null;
      error = "";
    } catch (e) { error = String(e); }
  }
  function openNameEditor(app: SeenApp) {
    editingNameFor = editingNameFor === app.id ? null : app.id;
    nameDraft = app.name;
  }

  async function openIconEditor(app: SeenApp) {
    editingIconFor = editingIconFor === app.id ? null : app.id;
    iconInput = app.iconSetting && app.iconSetting !== "off" ? app.iconSetting : "";
    iconSearch = app.name;
    iconChoices = [];
  }

  async function loadDiscordAssets() {
    const id = artApplicationId;
    if (discordAssetsLoading || !/^\d{17,20}$/.test(id)) {
      discordAssetsError = "Enter a valid Discord Application ID first.";
      return;
    }
    discordAssetsLoading = true;
    discordAssetsError = "";
    try {
      const assets = await invoke<DiscordArtAsset[]>("list_discord_art_assets", { applicationId: id });
      if (id !== artApplicationId) return;
      discordArtAppId = id;
      discordArtAssets = assets;
      discordAssetsLoaded = true;
    } catch (e) {
      discordAssetsError = String(e);
    } finally {
      discordAssetsLoading = false;
    }
  }
  function selectDiscordArtwork(asset: DiscordArtAsset, size: "large" | "small") {
    customDraft = size === "large" ? { ...customDraft, icon: asset.name } :
      { ...customDraft, smallIcon: asset.name };
    customDirty = true;
    customNotice = 'Selected "' + asset.name + '". Save to update Discord.';
  }
  function discordAssetPreview(asset: DiscordArtAsset) {
    return "https://cdn.discordapp.com/app-assets/" + artApplicationId + "/" + asset.id + ".png";
  }
  function customArtworkPreview(value: string | null): string | null {
    if (!value || value === "off") return null;
    if (value.startsWith("https://")) return value;
    const asset = discordArtAssets.find(item => item.name === value);
    return asset ? discordAssetPreview(asset) : null;
  }

  async function findIcons() {
    if (!iconSearch.trim() || iconSearching) return;
    iconSearching = true;
    try {
      iconChoices = await invoke<IconChoice[]>("find_icon_candidates", { query: iconSearch });
      error = "";
    } catch (e) { error = String(e); }
    finally { iconSearching = false; }
  }
  async function updateAppIcon(id: string, value: string) {
    try {
      snapshot = await invoke<Snapshot>("set_app_icon", { id, value });
      editingIconFor = null;
      error = "";
    } catch (e) { error = String(e); }
  }
  async function refreshCatalogue() {
    try { snapshot = await invoke<Snapshot>("refresh_icon_catalogue"); error = ""; }
    catch (e) { error = String(e); }
  }
  async function hideDashboard() { await invoke("hide_dashboard"); }

  function startPolling() {
    if (!timer) {
      refresh();
      timer = window.setInterval(refresh, 1500);
    }
  }

  function stopPolling() {
    if (timer) {
      clearInterval(timer);
      timer = undefined;
    }
  }

  function handleVisibilityChange() {
    if (document.hidden) {
      stopPolling();
    } else {
      startPolling();
    }
  }

  onMount(() => {
    getVersion().then((version) => { appVersion = version; }).catch(() => {});
    startPolling();
    loadStartup();
    loadWebRemote();
    document.addEventListener("visibilitychange", handleVisibilityChange);
    window.addEventListener("focus", startPolling);
    window.addEventListener("blur", handleVisibilityChange);

    const current = getCurrentWindow();
    const unlisten = current.onFocusChanged(({ payload }) => {
      invoke("set_dashboard_active", { active: payload }).catch(() => {});
      if (payload) {
        startPolling();
      } else {
        handleVisibilityChange();
      }
    });
    return () => {
      stopPolling();
      document.removeEventListener("visibilitychange", handleVisibilityChange);
      window.removeEventListener("focus", startPolling);
      window.removeEventListener("blur", handleVisibilityChange);
      unlisten.then((fn) => fn());
    };
  });

  $: filteredApps = snapshot.apps.filter((app) => {
    // Reserved OS/Discord rules are managed automatically, not as ordinary apps.
    if (/^(appcord(-desktop)?|discord(ptb|canary)?|lockapp|logonui)\.exe$/i.test(app.id)) return false;
    if (!(app.name + " " + app.id).toLowerCase().includes(search.toLowerCase())) return false;
    if (appFilter === "allowed") return app.decision === "Active" || app.decision === "Allowed";
    if (appFilter === "ignored") return app.decision !== "Active" && app.decision !== "Allowed";
    if (appFilter === "custom") return app.behavior !== "auto";
    return true;
  });
</script>

<div class="shell">
  <aside>
    <div class="brand">
      <img src={mark} alt="" />
      <div><strong>AppCord</strong><span>Your desktop activity, on Discord</span></div>
    </div>
    <nav>
      <button class:active={section === "home"} on:click={() => section = "home"}>Overview</button>
      <button class:active={section === "custom"} on:click={() => section = "custom"}>Custom Presence</button>
      <button class:active={section === "applications"} on:click={() => section = "applications"}>Applications</button>
      <button class:active={section === "rules"} on:click={() => section = "rules"}>Behavior</button>
      <button class:active={section === "appearance"} on:click={() => section = "appearance"}>Appearance</button>
      <button class:active={section === "about"} on:click={() => section = "about"}>About</button>
    </nav>
    <div class="service-state">
      <i class:online={snapshot.published}></i>
      <div><strong>{snapshot.paused ? "Paused" : snapshot.published ? `${snapshot.mode === "custom" ? "Custom" : "Automatic"} published` : snapshot.connected ? "Discord connected" : "Waiting for Discord"}</strong><span>Presence service stays lightweight in the background</span></div>
    </div>
  </aside>

  <main>
    <header>
      <div><span class="eyebrow">{section === "home" ? "Overview" : section}</span><h1>{section === "home" ? "Your presence, quietly handled." : section === "custom" ? "Your presence, your way." : section === "applications" ? "Applications" : section === "rules" ? "Behavior" : section === "appearance" ? "Appearance" : "AppCord"}</h1></div>
      <div class="header-actions"><button class="ghost" on:click={hideDashboard}>Hide dashboard</button><button class="primary" on:click={togglePause}>{!snapshot.settings.enabled ? "Enable sharing" : snapshot.paused ? "Resume" : "Pause"}</button></div>
    </header>

    {#if error}<div class="notice">{error}</div>{/if}

    {#if section === "home"}
      <div class="mode-picker" role="group" aria-label="Presence mode">
        <button class:chosen={!snapshot.paused && snapshot.mode === "automatic"} on:click={() => setMode("automatic")}>Automatic <span>Follow my apps</span></button>
        <button class:chosen={!snapshot.paused && snapshot.mode === "custom"} on:click={() => setMode("custom")}>Custom <span>My own activity</span></button>
        <button class:chosen={snapshot.paused} on:click={() => setMode("paused")}>Paused <span>Share nothing</span></button>
      </div>
      {#if snapshot.mode === "custom" && !snapshot.paused}
        <div class="custom-current"><span>Custom Presence stays active across every app until you pause, disable sharing, or exit AppCord.</span><button on:click={() => section = "custom"}>Edit custom activity →</button></div>
      {/if}
      <section class="hero-card">
        <div class="activity-copy">
          <span class="eyebrow">Current activity</span>
          <div class="live-line"><i class:online={snapshot.published && !snapshot.paused && snapshot.settings.enabled}></i>{snapshot.paused ? "Paused" : !snapshot.settings.enabled ? "Sharing off" : snapshot.published ? `${snapshot.mode === "custom" ? "Custom" : "Automatic"} activity published` : snapshot.connected ? "Discord connected, activity not published" : "Waiting for Discord"}</div>
          <div class="active-app-line">
            <AppIcon id={snapshot.currentName ?? "appcord.exe"} name={snapshot.currentName ?? "AppCord"} src={snapshot.currentIcon} size="large" />
            <div>
              <h2>{snapshot.currentName ?? "AppCord"}</h2>
              <p>{snapshot.paused ? "Presence paused" : snapshot.currentDetail}</p>
              <span>{snapshot.paused ? "Nothing is being shared" : snapshot.published ? "Discord accepted this AppCord activity" : snapshot.connected ? "Connected without an active AppCord payload" : "Waiting for Discord"}</span>
            </div>
          </div>
        </div>
        <div class="preview">
          <span>Discord preview</span>
          <div class="presence-card">
              <AppIcon id={snapshot.currentName ?? "appcord.exe"} name={snapshot.currentName ?? "AppCord"} src={snapshot.currentIcon} size="large" />
              <div><strong>AppCord</strong><b>{snapshot.paused ? "Presence paused" : snapshot.currentDetail}</b><small>{snapshot.mode === "custom" && snapshot.currentDetail === snapshot.customPresence.details ? (snapshot.customPresence.state || "Active on desktop") : snapshot.currentName ? "Active on desktop" : "AppCord is running"}</small></div>
            </div>
        </div>
      </section>

      <section class="quick-grid">
        <button class:enabled={snapshot.settings.ignoreGames} on:click={() => patchSettings({ ignoreGames: !snapshot.settings.ignoreGames })}><span>Games</span><strong>{snapshot.settings.ignoreGames ? "Stay out of the way" : "Use AppCord"}</strong><small>Games are ignored by default so their own RPC can take over.</small></button>
        <button class:enabled={snapshot.settings.ignoreNativeRpc} on:click={() => patchSettings({ ignoreNativeRpc: !snapshot.settings.ignoreNativeRpc })}><span>Native Rich Presence</span><strong>{snapshot.settings.ignoreNativeRpc ? "Avoid duplicates" : "Allow AppCord"}</strong><small>Known native-RPC apps such as SmoothTube are skipped by default.</small></button>
        <button class:enabled={snapshot.settings.backgroundEfficiency} on:click={() => patchSettings({ backgroundEfficiency: !snapshot.settings.backgroundEfficiency })}><span>Background efficiency</span><strong>{snapshot.settings.backgroundEfficiency ? "Automatic" : "Standard"}</strong><small>Reduce background resource priority while the dashboard is hidden.</small></button>
        <button class:enabled={snapshot.settings.onlineIcons} on:click={() => patchSettings({ onlineIcons: !snapshot.settings.onlineIcons })}><span>Online logos</span><strong>{snapshot.settings.onlineIcons ? "Enabled" : "Private by default"}</strong><small>Use public app artwork in Discord presence.</small></button>
      </section>
      <section class="quote"><span>APPCORD</span><strong>More of you, online.</strong></section>

    {:else if section === "custom"}
      <section class="panel custom-editor">
        <div class="custom-heading">
          <div>
            <span class="eyebrow">Custom Presence</span>
            <h2>Make it yours.</h2>
            <p>Choose what people see on Discord. AppCord stays the activity title, while you control the text and artwork.</p>
          </div>
          <span class:online={snapshot.mode === "custom" && snapshot.settings.enabled && !snapshot.paused} class="custom-mode-indicator">
            {snapshot.mode === "custom" && snapshot.settings.enabled && !snapshot.paused ? "Custom selected" : "Not currently sharing custom presence"}
          </span>
        </div>
        <div class="editor-grid">
          <div class="editor-form">
            <label for="custom-details">Activity details <small>2–128 characters</small></label>
            <input id="custom-details" maxlength="128" bind:value={customDraft.details} on:input={() => customDirty = true} placeholder="Lost in music 🎧" />
            <label for="custom-state">Activity state <small>Optional · up to 128 characters</small></label>
            <input id="custom-state" maxlength="128" bind:value={customDraft.state} on:input={() => customDirty = true} placeholder="Building my own little universe" />
            <div class="custom-controls">
              <label class="check-option"><input type="checkbox" checked={customDraft.icon === "off"} on:change={(e) => { customDraft = { ...customDraft, icon: e.currentTarget.checked ? "off" : null }; customDirty = true; }} /> Use AppCord logo</label>
              <label class="check-option"><input type="checkbox" checked={customDraft.timestampMode !== "off" || customDraft.showTimer} on:change={(e) => {
                customDraft = { ...customDraft, timestampMode: e.currentTarget.checked ? "since_session" : "off", showTimer: false };
                customDirty = true;
              }} /> Show elapsed time</label>
            </div>
            <details class="rpc-advanced">
              <summary>Advanced Rich Presence <span>Activity, artwork, time, party and buttons</span></summary>
              <div class="rpc-advanced-body">
                <label for="rpc-name">Activity name <small>Discord may display the registered application name instead</small></label>
                <input id="rpc-name" maxlength="128" bind:value={customDraft.activityName} on:input={() => customDirty = true} placeholder="AppCord" />
                <div class="rpc-paired">
                  <div><label for="rpc-type">Activity type</label>
                    <select id="rpc-type" value={customDraft.activityType} on:change={(e) => { customDraft = { ...customDraft, activityType: e.currentTarget.value as CustomPresence["activityType"] }; customDirty = true; }}>
                      <option value="playing">Playing</option><option value="watching">Watching</option>
                      <option value="listening">Listening</option><option value="competing">Competing</option>
                    </select>
                  </div>
                  <div><label for="rpc-display">Status display</label>
                    <select id="rpc-display" value={customDraft.displayType} on:change={(e) => { customDraft = { ...customDraft, displayType: e.currentTarget.value as CustomPresence["displayType"] }; customDirty = true; }}>
                      <option value="name">Name</option><option value="details">Details</option><option value="state">State</option>
                    </select>
                  </div>
                </div>
                <label for="rpc-app-id">Discord Application ID <small>Optional · use only an application you control</small></label>
                <input id="rpc-app-id" inputmode="numeric" maxlength="20" value={customDraft.applicationId ?? ""} on:input={(e) => { customDraft = { ...customDraft, applicationId: optionalString(e.currentTarget.value) }; customDirty = true; }} placeholder="Leave blank to use AppCord's ID" />
                <p class="rpc-hint">Discord branding and uploaded image keys belong to the selected Application ID. AppCord's fallback image also needs an asset named "appcord" in any other Discord application.</p>
                <label for="rpc-details-url">Details link <small>Optional HTTPS URL</small></label>
                <input id="rpc-details-url" type="url" value={customDraft.detailsUrl ?? ""} on:input={(e) => { customDraft = { ...customDraft, detailsUrl: optionalString(e.currentTarget.value) }; customDirty = true; }} placeholder="https://example.com/details" />
                <label for="rpc-state-url">State link <small>Optional HTTPS URL</small></label>
                <input id="rpc-state-url" type="url" value={customDraft.stateUrl ?? ""} on:input={(e) => { customDraft = { ...customDraft, stateUrl: optionalString(e.currentTarget.value) }; customDirty = true; }} placeholder="https://example.com/status" />
                <div class="rpc-subhead">Large artwork</div>
                <label for="custom-artwork">Large image <small>Uploaded asset key or public HTTPS image URL</small></label>
                <input id="custom-artwork" maxlength="1024" value={customDraft.icon === "off" ? "" : customDraft.icon ?? ""} on:input={(e) => { customDraft = { ...customDraft, icon: e.currentTarget.value.trim() || null }; customDirty = true; }} placeholder="Choose an uploaded asset below, or paste an image URL / asset key" />
                <div class="discord-art-picker">
                  <div><strong>Discord application artwork</strong><span>Browse image assets already uploaded to application {artApplicationId}. Asset keys are selected locally.</span></div>
                  <button class="ghost" disabled={discordAssetsLoading || !/^\d{17,20}$/.test(artApplicationId)} on:click={loadDiscordAssets}>{discordAssetsLoading ? "Loading…" : discordAssetsLoaded && discordArtAppId === artApplicationId ? "Refresh assets" : "Load uploaded assets"}</button>
                </div>
                {#if discordAssetsError}<p class="discord-assets-error">{discordAssetsError} You can still paste an asset key or image URL.</p>{/if}
                {#if discordAssetsLoaded && discordArtAssets.length === 0}<p class="rpc-hint">No uploaded assets were returned for this application. Check its Rich Presence Art Assets page.</p>{/if}
                {#if discordAssetsLoaded && discordArtAssets.length > 0}
                  <div class="discord-assets-gallery">
                    {#each discordArtAssets as asset (asset.id)}
                      <div class="discord-asset-choice">
                        <AppIcon id={asset.name} name={asset.name} src={discordAssetPreview(asset)}/>
                        <span title={asset.name}>{asset.name}</span>
                        <div><button class:chosen={customDraft.icon === asset.name} on:click={() => selectDiscordArtwork(asset,"large")}>Large</button><button class:chosen={customDraft.smallIcon === asset.name} on:click={() => selectDiscordArtwork(asset,"small")}>Small</button></div>
                      </div>
                    {/each}
                  </div>
                {/if}
                <label for="rpc-large-text">Hover text</label>
                <input id="rpc-large-text" maxlength="128" bind:value={customDraft.largeText} on:input={() => customDirty = true} placeholder="AppCord" />
                <label for="rpc-large-url">Image click-through URL</label>
                <input id="rpc-large-url" type="url" value={customDraft.largeUrl ?? ""} on:input={(e) => { customDraft = { ...customDraft, largeUrl: optionalString(e.currentTarget.value) }; customDirty = true; }} placeholder="https://example.com" />
                <div class="rpc-subhead">Small artwork <small>Registered asset key or public HTTPS image</small></div>
                <label for="rpc-small-icon">Small image</label>
                <input id="rpc-small-icon" value={customDraft.smallIcon ?? ""} on:input={(e) => { customDraft = { ...customDraft, smallIcon: optionalString(e.currentTarget.value) }; customDirty = true; }} placeholder="https://example.com/small.png or asset_key" />
                <label for="rpc-small-text">Small image hover text</label>
                <input id="rpc-small-text" maxlength="128" bind:value={customDraft.smallText} on:input={() => customDirty = true} placeholder="What is this?" />
                <label for="rpc-small-url">Small image click-through URL</label>
                <input id="rpc-small-url" type="url" value={customDraft.smallUrl ?? ""} on:input={(e) => { customDraft = { ...customDraft, smallUrl: optionalString(e.currentTarget.value) }; customDirty = true; }} placeholder="https://example.com" />
                <div class="rpc-subhead">Party <small>Only use actual participant counts</small></div>
                <div class="rpc-paired">
                  <div><label for="rpc-party-current">Current</label><input id="rpc-party-current" type="number" min="1" max="999" value={customDraft.partyCurrent ?? ""} on:input={(e) => { customDraft = { ...customDraft, partyCurrent: e.currentTarget.value ? Number(e.currentTarget.value) : null }; customDirty = true; }} placeholder="1" /></div>
                  <div><label for="rpc-party-max">Maximum</label><input id="rpc-party-max" type="number" min="1" max="999" value={customDraft.partyMax ?? ""} on:input={(e) => { customDraft = { ...customDraft, partyMax: e.currentTarget.value ? Number(e.currentTarget.value) : null }; customDirty = true; }} placeholder="4" /></div>
                </div>
                <div class="rpc-subhead">Timestamp</div>
                <label for="rpc-timestamp-mode">Timer behavior</label>
                <select id="rpc-timestamp-mode" value={customDraft.timestampMode === "off" && customDraft.showTimer ? "since_session" : customDraft.timestampMode} on:change={(e) => { customDraft = { ...customDraft, timestampMode: e.currentTarget.value as CustomPresence["timestampMode"], showTimer: false }; customDirty = true; }}>
                  <option value="off">No timestamp</option>
                  <option value="since_session">Since this custom session started</option>
                  <option value="since_connection">Since the last Discord connection</option>
                  <option value="since_app_start">Since AppCord started</option>
                  <option value="since_update">Since the last custom presence update</option>
                  <option value="custom">Custom start / end</option>
                </select>
                {#if customDraft.timestampMode === "custom"}
                  <div class="rpc-paired">
                    <div><label for="rpc-start">Start <small>Local time</small></label><input id="rpc-start" type="datetime-local" value={localTimestamp(customDraft.customStartAt)} on:change={(e) => { customDraft = { ...customDraft, customStartAt: readTimestamp(e.currentTarget.value) }; customDirty = true; }} /></div>
                    <div><label for="rpc-end">End <small>Local time</small></label><input id="rpc-end" type="datetime-local" value={localTimestamp(customDraft.customEndAt)} on:change={(e) => { customDraft = { ...customDraft, customEndAt: readTimestamp(e.currentTarget.value) }; customDirty = true; }} /></div>
                  </div>
                {/if}
                <p class="rpc-hint">Discord renders these as elapsed/remaining time. Its timer field cannot display an arbitrary live local clock.</p>
                <div class="rpc-subhead">Activity buttons <small>Maximum two · only viewers can click them</small></div>
                {#each customDraft.buttons as button, i (i)}
                  <div class="rpc-button-editor">
                    <div><label for={"rpc-button-label-" + i}>Button {i+1} label</label>
                      <input id={"rpc-button-label-" + i} maxlength="32" value={button.label} on:input={(e) => changeButton(i,"label",e.currentTarget.value)} placeholder="Learn more"/>
                    </div>
                    <div><label for={"rpc-button-url-" + i}>HTTPS URL</label>
                      <input id={"rpc-button-url-" + i} type="url" value={button.url} on:input={(e) => changeButton(i,"url",e.currentTarget.value)} placeholder="https://example.com"/>
                    </div>
                    <button class="ghost" aria-label={"Remove button " + (i+1)} on:click={() => { customDraft = { ...customDraft, buttons: customDraft.buttons.filter((_,index)=>index!==i) }; customDirty = true; }}>Remove</button>
                  </div>
                {/each}
                {#if customDraft.buttons.length < 2}
                  <button class="ghost rpc-add-button" on:click={() => { customDraft = { ...customDraft, buttons: [...customDraft.buttons,{label:"",url:""}] }; customDirty = true; }}>+ Add button</button>
                {/if}
              </div>
            </details>
            <div class="editor-actions">
              <button class="primary" disabled={customDraft.details.trim().length < 2 || customDraft.details.length > 128} on:click={saveCustom}>Save & use Custom Presence</button>
              <button class="ghost" on:click={() => setMode("automatic")}>Return to Automatic</button>
            </div>
            {#if customDirty}<span class="draft-note">Unsaved changes are only visible in this editor.</span>{/if}
            {#if customNotice}<span class="saved-note">{customNotice}</span>{/if}
          </div>
          <div class="editor-preview">
            <span class="eyebrow">PREVIEW · YOUR DRAFT</span>
            <div class="presence-card">
              <AppIcon id="appcord.exe" name="AppCord" src={customArtworkPreview(customDraft.icon)} size="large"/>
              <div><strong>AppCord</strong><b>{customDraft.details.trim() || "Your activity"}</b><small>{customDraft.state.trim() || "Active on desktop"}</small>
                {#if customDraft.showTimer || customDraft.timestampMode !== "off"}<small class="timer-hint">◷ Timestamp enabled</small>{/if}
              </div>
            </div>
            <div class="rpc-preview-meta">
              <span>{customDraft.activityType === "listening" ? "Listening to" : customDraft.activityType === "watching" ? "Watching" : customDraft.activityType === "competing" ? "Competing in" : "Playing"} {customDraft.activityName || "AppCord"}</span>
              <span>Status display: {customDraft.displayType}</span>
              {#if customDraft.smallIcon && customDraft.smallIcon !== "off"}<span>Small artwork: {customDraft.smallIcon.startsWith("https://") ? "Custom image" : customDraft.smallIcon}</span>{/if}
              {#if customDraft.partyCurrent !== null && customDraft.partyMax !== null}<span>Party: {customDraft.partyCurrent} of {customDraft.partyMax}</span>{/if}
              {#if customDraft.buttons.length}<div class="rpc-preview-buttons">{#each customDraft.buttons as button, i (i)}<span>{button.label || "Button " + (i+1)}</span>{/each}</div>{/if}
            </div>
            <p>This is an approximate preview; Discord controls its final layout. Custom Presence is separate from your Discord profile status and stays active regardless of which app you launch.</p>
          </div>
        </div>
      </section>
      <section class="panel preset-panel">
        <div class="panel-head">
          <div><span class="eyebrow">Saved locally</span><h2>Your presets</h2><p>Save the current editor as a reusable activity. Presets don't require another Discord application ID.</p></div>
          <span class="preset-count">{snapshot.customPresets.length}/12</span>
        </div>
        <div class="preset-save">
          <input maxlength="40" bind:value={presetName} placeholder="Name this preset…" aria-label="Preset name" />
          <button class="primary" disabled={!presetName.trim()} on:click={storePreset}>Save preset</button>
        </div>
        {#if snapshot.customPresets.length === 0}
          <p class="preset-empty">No presets yet. Save an activity above to switch to it later.</p>
        {:else}
          <div class="preset-list">
            {#each snapshot.customPresets as preset (preset.name)}
              <div class="preset-item">
                <div><strong>{preset.name}</strong><span>{preset.presence.details}</span></div>
                <div class="preset-actions">
                  <button on:click={() => usePreset(preset.name)}>Use</button>
                  <button class="delete-preset" on:click={() => deletePreset(preset.name)} aria-label={"Delete preset " + preset.name}>Remove</button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </section>

    {:else if section === "applications"}
      <section class="panel">
        <div class="panel-head">
          <div><span class="eyebrow">Your applications</span><h2>What AppCord can show</h2><p>Choose which apps appear on Discord. Games and apps with their own presence stay out of the way by default.</p></div>
          <input bind:value={search} placeholder="Find an app…" aria-label="Search applications" />
        </div>
        <div class="filter-bar" role="group" aria-label="Application filters">
          <button class:chosen={appFilter === "all"} on:click={() => appFilter = "all"}>All</button>
          <button class:chosen={appFilter === "allowed"} on:click={() => appFilter = "allowed"}>Allowed</button>
          <button class:chosen={appFilter === "ignored"} on:click={() => appFilter = "ignored"}>Ignored</button>
          <button class:chosen={appFilter === "custom"} on:click={() => appFilter = "custom"}>Customized</button>
          <span>{filteredApps.length} {filteredApps.length === 1 ? "app" : "apps"}</span>
        </div>
        <div class="app-list">
          {#if filteredApps.length === 0}<div class="empty">No matching applications yet. Try another filter or use your computer normally to discover more apps.</div>{/if}
          {#each filteredApps as app}
            <div class="app-row">
              <AppIcon id={app.id} name={app.name} src={snapshot.settings.onlineIcons ? app.icon : null} />
              <div class="app-name">
                <strong>{app.name}</strong><span>{app.id}</span>
                <button class="icon-edit-trigger" on:click={() => openNameEditor(app)} aria-expanded={editingNameFor === app.id} aria-label={"Edit displayed name for " + app.name}>Edit name</button>
                <button class="icon-edit-trigger" on:click={() => openIconEditor(app)} aria-expanded={editingIconFor === app.id} aria-label={"Configure icon for " + app.name}>
                  {app.iconSetting === "off" ? "AppCord icon" : app.iconSetting ? "Custom icon" : app.icon ? "Change icon" : "Find or set icon"}
                </button>
              </div>
              <span class:muted={app.decision !== "Active" && app.decision !== "Allowed"} class="decision">{app.decision === "Active" ? "Allowed" : app.decision}</span>
              <select value={app.behavior} on:change={(e) => setBehavior(app.id, (e.currentTarget as HTMLSelectElement).value as Behavior)}>
                <option value="auto">Automatic</option><option value="always">Always use AppCord</option><option value="disabled">Never show</option><option value="game">Treat as game</option><option value="native_rpc">Has native RPC</option>
              </select>
            </div>
            {#if editingNameFor === app.id}
              <div class="app-icon-editor">
                <div><strong>Display name for {app.id}</strong><span>AppCord normally uses Windows' installed-app name. If Windows has no named shortcut, choose the label you want to show on Discord. This setting stays on your PC.</span></div>
                <input maxlength="80" bind:value={nameDraft} aria-label={"Display name for " + app.id} placeholder="Name as it should appear on Discord" />
                <div class="icon-editor-actions">
                  <button class="primary" disabled={!nameDraft.trim() || nameDraft.trim().length > 80} on:click={() => updateAppName(app.id, nameDraft)}>Save name</button>
                  <button on:click={() => updateAppName(app.id, "")}>Use automatic name</button>
                  <button on:click={() => editingNameFor = null}>Cancel</button>
                </div>
              </div>
            {/if}
            {#if editingIconFor === app.id}
              <div class="app-icon-editor">
                <div><strong>Icon for {app.name}</strong><span>Automatic finds an exact match in the online catalogue. If none exists, AppCord's logo is used. A custom icon must be a public HTTPS image URL.</span></div>
                <div class="icon-finder">
                  <input bind:value={iconSearch} placeholder="Search the icon catalogue…" aria-label={"Search icons for " + app.name} />
                  <button class="ghost" disabled={!snapshot.settings.onlineIcons || !snapshot.iconCatalogue.ready || iconSearching || iconSearch.trim().length < 2} on:click={findIcons}>
                    {iconSearching ? "Searching…" : "Find icon"}
                  </button>
                </div>
                {#if !snapshot.settings.onlineIcons}<span>Enable online icons in Appearance to search and publish external artwork.</span>{/if}
                {#if snapshot.settings.onlineIcons && !snapshot.iconCatalogue.ready}<span>Icon catalogue is not ready yet. Refresh it from Appearance.</span>{/if}
                {#if iconChoices.length > 0}
                  <div class="icon-choices">
                    {#each iconChoices as choice (choice.url)}
                      <button on:click={() => updateAppIcon(app.id, choice.url)} aria-label={"Use icon " + choice.name}>
                        <AppIcon id={app.id} name={choice.name} src={choice.url} />
                        <span>{choice.name}</span>
                      </button>
                    {/each}
                  </div>
                {:else if iconSearch && !iconSearching && snapshot.iconCatalogue.ready}
                  <span>Search the catalogue for a matching brand; if nothing matches, use a direct image URL or keep AppCord's logo.</span>
                {/if}
                <input bind:value={iconInput} placeholder="https://example.com/icon.png" aria-label={"Custom icon URL for " + app.name} />
                <div class="icon-editor-actions">
                  <button on:click={() => updateAppIcon(app.id, "auto")}>Auto</button>
                  <button on:click={() => updateAppIcon(app.id, "off")}>Use AppCord icon</button>
                  <button class="primary" disabled={!iconInput.trim().startsWith("https://")} on:click={() => updateAppIcon(app.id, iconInput.trim())}>Use URL</button>
                  <button on:click={() => editingIconFor = null}>Cancel</button>
                </div>
              </div>
            {/if}
          {/each}
        </div>
      </section>

    {:else if section === "rules"}
      <section class="panel settings">
        <div><span class="eyebrow">Defaults</span><h2>Stay useful without getting in the way.</h2></div>
        <label>
          <div><strong>Share my desktop activity</strong><span>Off on a fresh installation. Choose to share before AppCord publishes any activity.</span></div>
          <input type="checkbox" aria-label="Share desktop activity on Discord" checked={snapshot.settings.enabled} on:change={() => patchSettings({enabled: !snapshot.settings.enabled})}/>
        </label>
        <label>
          <div>
            <strong>Launch when I sign in</strong>
            <span>{startup?.available ? "Start quietly in the tray. Off until you enable it." : "Available after installing a standalone AppCord release; development builds cannot register startup."}</span>
          </div>
          <input type="checkbox" aria-label="Launch AppCord when I sign in" checked={startup?.enabled ?? false} disabled={!startup?.available || updatingStartup} on:change={toggleStartup}/>
        </label>
        <label><div><strong>Ignore games</strong><span>Recommended. Most games already manage their own Discord activity.</span></div><input type="checkbox" checked={snapshot.settings.ignoreGames} on:change={() => patchSettings({ ignoreGames: !snapshot.settings.ignoreGames })}/></label>
        <label><div><strong>Ignore known native-RPC apps</strong><span>AppCord maintains a conservative list and lets you mark more apps yourself.</span></div><input type="checkbox" checked={snapshot.settings.ignoreNativeRpc} on:change={() => patchSettings({ ignoreNativeRpc: !snapshot.settings.ignoreNativeRpc })}/></label>
        <label><div><strong>Background efficiency</strong><span>Use OS-appropriate power-saving behavior when the dashboard is hidden.</span></div><input type="checkbox" checked={snapshot.settings.backgroundEfficiency} on:change={() => patchSettings({ backgroundEfficiency: !snapshot.settings.backgroundEfficiency })}/></label>
        <label class="range"><div><strong>Switch delay</strong><span>Wait before changing presence to a newly focused app.</span></div><div><input type="range" min="1" max="15" step="1" aria-label="Application switch delay in seconds" value={switchDelayDraft} on:input={(e) => { switchDelayDraft = Number(e.currentTarget.value); switchDelayEditing = true; }} on:change={commitSwitchDelay} on:blur={commitSwitchDelay}/><b aria-live="off">{switchDelayDraft}s</b></div></label>
        <label class="range"><div><strong>Desktop inactivity timeout</strong><span>In Automatic mode, keep the last app briefly after Win+D, minimizing everything, or clicking the desktop, then show “Active on Desktop”.</span></div><div><input type="range" min="5" max="60" step="1" aria-label="Desktop inactivity timeout in seconds" value={desktopTimeoutDraft} on:input={(e) => { desktopTimeoutDraft = Number(e.currentTarget.value); desktopTimeoutEditing = true; }} on:change={commitDesktopTimeout} on:blur={commitDesktopTimeout}/><b aria-live="off">{desktopTimeoutDraft}s</b></div></label>
      </section>
      <section class="panel settings">
        <div><span class="eyebrow">Local Web Remote</span><h2>Control AppCord from this PC, your Wi-Fi, or your tailnet.</h2></div>
        <label>
          <div><strong>Enable browser control</strong><span>Off by default. Local mode binds only to 127.0.0.1.</span></div>
          <input type="checkbox" aria-label="Enable Local Web Remote" checked={webRemote?.enabled ?? false} disabled={updatingWebRemote} on:change={() => updateWebRemote(!(webRemote?.enabled ?? false))}/>
        </label>
        <label>
          <div><strong>Allow access on this private LAN</strong><span>Binds to one detected private Wi-Fi/Ethernet address and requires browser pairing. It never uses 0.0.0.0.</span></div>
          <input type="checkbox" aria-label="Enable private LAN Web Remote" checked={webRemote?.lanModeEnabled ?? false} disabled={updatingWebRemote} on:change={() => updateWebRemote(webRemote?.enabled ?? false, false, !(webRemote?.lanModeEnabled ?? false))}/>
        </label>
        <label>
          <div><strong>Allow access through Tailscale</strong><span>Requires a detected Tailscale interface and a paired browser session. AppCord never falls back to Wi-Fi, Ethernet, or 0.0.0.0.</span></div>
          <input type="checkbox" aria-label="Enable Tailscale Web Remote" checked={webRemote?.remoteModeEnabled ?? false} disabled={updatingWebRemote} on:change={() => updateWebRemote(webRemote?.enabled ?? false, !(webRemote?.remoteModeEnabled ?? false), false)}/>
        </label>
        {#if webRemote?.lanModeEnabled}
          <label>
            <div><strong>Private LAN address</strong><span>Leave blank when exactly one safe address is detected. Enter the displayed Wi-Fi/Ethernet IPv4 address when multiple exist.</span></div>
            <div class="header-actions"><input type="text" bind:value={webRemoteLanAddress} aria-label="Private LAN address" placeholder="192.168.1.20" disabled={updatingWebRemote}/><button class="ghost" disabled={updatingWebRemote || !webRemote} on:click={() => updateWebRemote()}>Apply</button></div>
          </label>
        {/if}
        <label>
          <div><strong>Local port</strong><span>{webRemote?.running && webRemote.url ? `Running at ${webRemote.url}` : "Listener stopped"}</span></div>
          <div class="header-actions">
            <input type="number" min="1" max="65535" bind:value={webRemotePort} aria-label="Local Web Remote port" disabled={updatingWebRemote}/>
            <button class="ghost" disabled={updatingWebRemote || !webRemote} on:click={() => updateWebRemote()}>Apply</button>
          </div>
        </label>
        {#if webRemote?.error}
          <div class="catalogue-row"><div><strong>Listener needs attention</strong><span>{webRemote.error}</span></div></div>
        {/if}
        {#if (webRemote?.remoteModeEnabled || webRemote?.lanModeEnabled) && webRemote?.running}
          <div class="catalogue-row">
            <div><strong>Pairing code</strong><span>Enter this one-time code in the remote browser. It rotates after pairing.</span></div>
            <div class="header-actions"><b>{webRemote.pairingCode ?? "Unavailable"}</b><button class="ghost" on:click={loadWebRemote}>Refresh</button></div>
          </div>
        {/if}
      </section>

    {:else if section === "appearance"}
      <section class="panel settings">
        <div><span class="eyebrow">Presence</span><h2>Keep it recognizably AppCord.</h2></div>
        <label><div><strong>Automatic online icons</strong><span>One shared catalogue download, with exact-name matching and a local cache. No per-app names or window titles are sent in search requests.</span></div><input type="checkbox" checked={snapshot.settings.onlineIcons} on:change={() => patchSettings({ onlineIcons: !snapshot.settings.onlineIcons })}/></label>
        <div class="catalogue-row">
          <div>
            <strong>Icon catalogue</strong>
            <span>{!snapshot.settings.onlineIcons ? "Off · no catalogue requests" : snapshot.iconCatalogue.refreshing ? "Refreshing in background…" : snapshot.iconCatalogue.ready ? "Ready · " + snapshot.iconCatalogue.matchedApps + " automatic matches cached" : "Waiting for first download"}</span>
            {#if snapshot.settings.onlineIcons && snapshot.iconCatalogue.error}<span class="catalogue-error">{snapshot.iconCatalogue.error}</span>{/if}
          </div>
          <button class="ghost" disabled={!snapshot.settings.onlineIcons || snapshot.iconCatalogue.refreshing} on:click={refreshCatalogue}>Refresh catalogue</button>
        </div>
        <p class="privacy-note">AppCord only downloads a public icon index, then matches app names locally. Discord and the image host receive requests for displayed icons. Unknown apps keep the AppCord image rather than getting an unrelated logo. Manage individual icons under Applications.</p>
        <div class="brand-sample"><img src={mark} alt="AppCord mark"/><div><strong>AppCord</strong><span>Your desktop activity, on Discord</span></div></div>
      </section>

    {:else}
      <section class="panel about"><img src={mark} alt="AppCord mark"/><span class="eyebrow">AppCord{appVersion ? ` ${appVersion}` : ""}</span><h2>Your desktop activity, on Discord</h2><p>Minimal presence automation by Northwind Lab. No window titles, documents or browser URLs are needed for the default experience.</p><p>New in beta.7: safer settings recovery, stricter custom media links, and stability improvements.</p><blockquote>More of you, online.</blockquote></section>
    {/if}
  </main>
</div>
