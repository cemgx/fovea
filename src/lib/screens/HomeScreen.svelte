<script lang="ts">
  import { FolderOpen, Loader2 } from 'lucide-svelte';
  import { Button, CompareSlider, Dropzone, toast } from '$lib/components';
  import DemoArtwork from '$lib/showcase/DemoArtwork.svelte';
  import { appState } from '$lib/state/app.svelte';
  import { t } from '$lib/i18n';

  let demoPosition = $state(52);

  function handleBrowserFiles(files: File[]) {
    // In Tauri runtime, native onDragDropEvent handles Explorer drops with real disk paths.
    // This fallback supports HTML5 file input / browser preview mode.
    const paths = files
      .map((f) => (f as File & { path?: string }).path)
      .filter((p): p is string => typeof p === 'string' && p.length > 0);
    if (paths.length > 0) {
      void appState.openMediaPaths(paths);
    } else if (files.length > 0) {
      void appState.browseAndOpenMedia(true);
    }
  }

  function handleWindowPaste(event: ClipboardEvent) {
    if (appState.route !== 'home') return;
    const active = document.activeElement;
    if (
      active &&
      (active.tagName === 'INPUT' ||
        active.tagName === 'TEXTAREA' ||
        (active as HTMLElement).isContentEditable)
    ) {
      return;
    }

    const items = event.clipboardData?.items;
    if (!items) return;

    for (const item of Array.from(items)) {
      if (item.kind === 'file' && item.type.startsWith('image/')) {
        const file = item.getAsFile();
        const filePath = (file as (File & { path?: string }) | null)?.path;
        if (filePath) {
          event.preventDefault();
          void appState.openMediaPaths([filePath]);
          return;
        }
        event.preventDefault();
        toast.info(
          t('home.clipboardUnsupportedTitle'),
          t('home.clipboardUnsupportedBody')
        );
        return;
      }
    }
  }
</script>

<svelte:window onpaste={handleWindowPaste} />

<div class="home-canvas">
  <div class="home-stage">
    <div class="home-header">
      <h1 class="home-heading">{t('home.heading')}</h1>
    </div>

    <div class="home-drop-shell {appState.dragOverWindow ? 'is-native-drag' : ''}">
      <Dropzone
        title={t('home.dropTitle')}
        subtitle={t('home.dropSubtitle')}
        activeTitle={t('home.dropActive')}
        multiple={true}
        disabled={appState.studioProbing}
        onfiles={handleBrowserFiles}
        class="home-dropzone-inner"
      >
        {#snippet preview()}
          <div class="demo-frame">
            <CompareSlider
              bind:position={demoPosition}
              beforeLabel={t('home.demoBefore')}
              afterLabel={t('home.demoAfter')}
              ariaLabel={t('home.demoAria')}
              aspectRatio="16 / 9"
            >
              {#snippet before()}
                <DemoArtwork variant="before" />
              {/snippet}
              {#snippet after()}
                <DemoArtwork variant="after" />
              {/snippet}
            </CompareSlider>
          </div>
        {/snippet}

        {#snippet actions()}
          <div class="home-cta-stack">
            <Button
              variant="primary"
              size="lg"
              loading={appState.studioProbing}
              onclick={() => void appState.browseAndOpenMedia(true)}
            >
              {#snippet icon()}
                {#if appState.studioProbing}
                  <Loader2 size={17} strokeWidth={1.75} />
                {:else}
                  <FolderOpen size={17} strokeWidth={1.75} />
                {/if}
              {/snippet}
              {appState.studioProbing ? t('home.loadingMedia') : t('home.selectFile')}
            </Button>

            <span class="home-shortcut-hint">{t('home.pasteHint')}</span>
          </div>
        {/snippet}
      </Dropzone>
    </div>
  </div>
</div>

<style>
  .home-canvas {
    flex: 1;
    min-height: 0;
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-6) var(--space-8);
    overflow-y: auto;
  }

  .home-stage {
    width: 100%;
    max-width: 680px;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .home-header {
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .home-heading {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 600;
    letter-spacing: -0.025em;
    color: var(--text-primary);
    text-align: center;
  }

  .home-drop-shell {
    border-radius: var(--radius-2xl);
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .home-drop-shell.is-native-drag {
    transform: scale(0.992);
    outline: 2px solid var(--accent-tertiary);
    outline-offset: 4px;
  }

  .demo-frame {
    width: 100%;
    max-width: 560px;
    margin: 0 auto;
  }

  .home-cta-stack {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
  }

  .home-shortcut-hint {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
    letter-spacing: -0.005em;
  }
</style>
