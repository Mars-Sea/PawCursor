import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ArrowUpRight, ChevronDown, Download, Github, Plus, Shield, ShieldCheck, Zap } from 'lucide-react';
import { AdminAuthModal } from './components/AdminAuthModal';
import { CreatorStudioSection } from './components/CreatorStudioSection';
import { MarketplaceSection } from './components/MarketplaceSection';
import { PetDetailModal } from './components/PetDetailModal';
import { PetOverlayCanvas, type OverlayController } from './components/PetOverlayCanvas';
import { PetStickerPreview } from './components/PetStickerPreview';
import { PlaygroundSection } from './components/PlaygroundSection';
import {
  FALLBACK_APP_VERSION,
  LINUX_ARM64_APPIMAGE_URL,
  LINUX_ARM64_DEB_URL,
  LINUX_X64_APPIMAGE_URL,
  LINUX_X64_DEB_URL,
  MAC_ARM64_URL,
  MAC_X64_URL,
  MIRROR_NODES,
  RELEASES_URL,
  REPO_URL,
  WIN_ARM64_URL,
  WIN_X64_URL,
  fetchLatestReleaseVersion,
  resolveDownloadUrl,
  type DownloadChannel,
} from './config/downloads';
import { SEED_PETS } from './data/seedPets';
import { decodeTomlShareHash } from './engine/petPacker';
import { WasmPetEngine } from './engine/wasmEngine';
import { COPY, type Lang } from './i18n/translations';
import {
  AdminAuthError,
  deleteMarketplacePet,
  downloadPetPack,
  fetchAdminSession,
  fetchMarketplacePets,
  getLikedIds,
  loginAdminSession,
  logoutAdminSession,
  togglePetLike,
  updateMarketplacePet,
  type UpdatePetPayload,
} from './services/marketplace';
import type { EngineSettings, MarketplacePet, PetActionMeta } from './types/pet';

type ActiveTab = 'play' | 'market';

export function App() {
  const [lang, setLang] = useState<Lang>('zh');
  const [activeTab, setActiveTab] = useState<ActiveTab>(() => {
    if (typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('tab') === 'market') {
      return 'market';
    }
    return 'play';
  });
  const [publishOpen, setPublishOpen] = useState(false);
  const [downloadMenuOpen, setDownloadMenuOpen] = useState(false);
  const [appVersion, setAppVersion] = useState<string>(FALLBACK_APP_VERSION);
  const [channelOverride, setChannelOverride] = useState<DownloadChannel | null>(null);
  const [mirrorIndex, setMirrorIndex] = useState(0);
  const downloadChannel: DownloadChannel = channelOverride ?? (lang === 'zh' ? 'mirror' : 'direct');
  const activeMirrorNode = MIRROR_NODES[mirrorIndex] ?? MIRROR_NODES[0];

  const [engine, setEngine] = useState<WasmPetEngine | null>(null);
  const [engineError, setEngineError] = useState<string | null>(null);

  const [pets, setPets] = useState<MarketplacePet[]>(SEED_PETS);
  const marketLoad = useRef<ReturnType<typeof fetchMarketplacePets> | null>(null);
  const [marketReady, setMarketReady] = useState(false);
  const [cloudEnabled, setCloudEnabled] = useState(false);
  const [adminConfigured, setAdminConfigured] = useState(false);
  const [isAdmin, setIsAdmin] = useState(false);
  const [adminModalOpen, setAdminModalOpen] = useState(false);
  const [likedIds, setLikedIds] = useState<Set<string>>(() => getLikedIds());
  const [inspectedPet, setInspectedPet] = useState<MarketplacePet | null>(null);
  const [inspectEditMode, setInspectEditMode] = useState(false);
  const [activeActions, setActiveActions] = useState<PetActionMeta[]>([]);
  const [isResting, setIsResting] = useState(false);
  const [toast, setToast] = useState<string | null>(null);

  const [settings, setSettings] = useState<EngineSettings>({
    petId: 'orange',
    sizePercent: 100,
    replaceCursor: false,
    yarnEnabled: true,
    soundEnabled: false,
    swipeToNest: true,
    visible: true,
  });

  const controllerRef = useRef<OverlayController | null>(null);
  const downloadMenuRef = useRef<HTMLDivElement | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 2800);
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void fetchLatestReleaseVersion(controller.signal).then((latest) => {
      if (latest) setAppVersion(latest);
    });
    return () => controller.abort();
  }, []);

  useEffect(() => {
    if (!downloadMenuOpen) return;
    const onDown = (e: PointerEvent) => {
      if (downloadMenuRef.current && !downloadMenuRef.current.contains(e.target as Node)) {
        setDownloadMenuOpen(false);
      }
    };
    window.addEventListener('pointerdown', onDown);
    return () => window.removeEventListener('pointerdown', onDown);
  }, [downloadMenuOpen]);

  const activatePetInEngine = useCallback(
    async (eng: WasmPetEngine, pet: MarketplacePet) => {
      if (pet.tomlText) {
        const res = eng.loadToml(pet.slug || pet.id, pet.tomlText);
        if (!res.ok) {
          showToast(res.error || 'Failed to load pet');
          return false;
        }
        setActiveActions(res.actions || []);
        return true;
      }
      return false;
    },
    [showToast],
  );

  useEffect(() => {
    let cancelled = false;
    const marketRequest = fetchMarketplacePets();
    marketLoad.current = marketRequest;
    void marketRequest.then((market) => {
      if (cancelled) return;
      // Keep shared pets and drafts added while the catalog was in flight.
      setPets((current) => [
        ...current.filter((pet) => !market.pets.some((item) => item.id === pet.id)),
        ...market.pets,
      ]);
      setCloudEnabled(market.cloudEnabled);
      setMarketReady(true);
    });

    void Promise.all([marketRequest, fetchAdminSession()]).then(([, adminSession]) => {
      if (cancelled) return;
      setAdminConfigured(adminSession.configured);
      setIsAdmin(adminSession.authenticated);

      const params = new URLSearchParams(window.location.search);
      if (params.get('admin') === '1') {
        setActiveTab('market');
        if (!adminSession.authenticated) {
          setAdminModalOpen(true);
        }
        params.delete('admin');
        const nextSearch = params.toString();
        const nextUrl = `${window.location.pathname}${nextSearch ? `?${nextSearch}` : ''}${window.location.hash}`;
        window.history.replaceState(null, '', nextUrl);
      }
    });

    (async () => {
      try {
        const eng = await WasmPetEngine.load();
        if (cancelled) return;
        let initialPet = SEED_PETS.find((p) => p.id === 'orange') || SEED_PETS[0];
        const shared = decodeTomlShareHash(window.location.hash);
        if (shared) {
          const check = eng.validateToml(shared.id, shared.toml, false);
          if (check.ok) {
            const sharedPet: MarketplacePet = {
              id: `shared-${shared.id}`,
              slug: shared.id,
              name: check.name || shared.id,
              author: check.author || 'Shared',
              description: check.description || '',
              kind: 'rig',
              voice: check.voice || 'MEOW!',
              nestStyle: check.nestStyle || 'cushion',
              gait: check.gait || 'step',
              actionsCount: check.actions?.length || 0,
              tomlText: shared.toml,
              likes: 0,
              downloads: 0,
              createdAt: new Date().toISOString(),
            };
            setPets((current) => [sharedPet, ...current]);
            initialPet = sharedPet;
          }
        }

        setEngine(eng);

        if (initialPet) {
          await activatePetInEngine(eng, initialPet);
          if (!cancelled) {
            setSettings((prev) => ({ ...prev, petId: initialPet.id }));
          }
        }
      } catch (err) {
        if (!cancelled) {
          setEngineError(err instanceof Error ? err.message : 'Failed to initialize WASM engine');
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [activatePetInEngine]);

  const activePet = useMemo(
    () => pets.find((p) => p.id === settings.petId) || pets[0] || SEED_PETS[0],
    [pets, settings.petId],
  );

  const handleSelectPet = useCallback(
    async (pet: MarketplacePet) => {
      if (!engine) return;
      setPets((prev) => (prev.some((p) => p.id === pet.id) ? prev : [pet, ...prev]));
      const ok = await activatePetInEngine(engine, pet);
      if (ok) {
        setSettings((prev) => ({ ...prev, petId: pet.id, visible: true }));
        showToast(lang === 'zh' ? `已切换：${pet.name}` : `Active: ${pet.name}`);
      }
    },
    [engine, activatePetInEngine, showToast, lang],
  );

  const handleUpdateSettings = useCallback((patch: Partial<EngineSettings>) => {
    setSettings((prev) => ({ ...prev, ...patch }));
  }, []);

  const handleToggleLike = useCallback(
    async (pet: MarketplacePet) => {
      const { liked, likes } = await togglePetLike(pet, (await marketLoad.current)?.cloudEnabled ?? false);
      setLikedIds((prev) => {
        const next = new Set(prev);
        if (liked) next.add(pet.id);
        else next.delete(pet.id);
        return next;
      });
      setPets((prev) => prev.map((p) => (p.id === pet.id ? { ...p, likes } : p)));
    },
    [],
  );

  const handleDownloadPet = useCallback(
    async (pet: MarketplacePet) => {
      try {
        const downloads = await downloadPetPack(pet, (await marketLoad.current)?.cloudEnabled ?? false);
        setPets((prev) => prev.map((p) => (p.id === pet.id ? { ...p, downloads } : p)));
        showToast(`${pet.slug}-pawcursor-pet.zip`);
      } catch (err) {
        showToast(err instanceof Error ? err.message : 'Download failed');
      }
    },
    [showToast],
  );

  const handlePublished = useCallback(
    (pet: MarketplacePet, savedToCloud: boolean) => {
      setPets((prev) => [pet, ...prev.filter((p) => p.id !== pet.id)]);
      setActiveTab('market');
      if (engine) {
        void activatePetInEngine(engine, pet).then((ok) => {
          if (ok) setSettings((prev) => ({ ...prev, petId: pet.id, visible: true }));
        });
      }
      showToast(savedToCloud ? COPY[lang].publish.publishedCloud : COPY[lang].publish.publishedLocal);
    },
    [engine, activatePetInEngine, lang, showToast],
  );

  const handleInspectPet = useCallback((pet: MarketplacePet, editMode = false) => {
    setInspectEditMode(editMode);
    setInspectedPet(pet);
  }, []);

  const handleAdminUnlock = useCallback(
    async (secret: string) => {
      if (cloudEnabled) {
        await loginAdminSession(secret);
      }
      setIsAdmin(true);
      setAdminModalOpen(false);
      setActiveTab('market');
      showToast(COPY[lang].admin.unlockedToast);
    },
    [cloudEnabled, lang, showToast],
  );

  const handleAdminLogout = useCallback(async () => {
    if (cloudEnabled) {
      await logoutAdminSession();
    }
    setIsAdmin(false);
    setInspectEditMode(false);
    showToast(COPY[lang].admin.loggedOutToast);
  }, [cloudEnabled, lang, showToast]);

  const handleUpdatePet = useCallback(
    async (pet: MarketplacePet, patch: UpdatePetPayload) => {
      try {
        const updated = await updateMarketplacePet(pet, patch, cloudEnabled);
        setPets((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
        setInspectedPet((cur) => (cur?.id === updated.id ? updated : cur));
        if (engine && settings.petId === updated.id) {
          await activatePetInEngine(engine, updated);
        }
        showToast(COPY[lang].admin.savedToast);
      } catch (err) {
        if (err instanceof AdminAuthError) {
          setIsAdmin(false);
          setAdminModalOpen(true);
          showToast(COPY[lang].admin.sessionExpired);
        }
        throw err;
      }
    },
    [cloudEnabled, engine, settings.petId, activatePetInEngine, lang, showToast],
  );

  const handleDeletePet = useCallback(
    async (pet: MarketplacePet) => {
      try {
        await deleteMarketplacePet(pet, cloudEnabled);
        const remaining = pets.filter((p) => p.id !== pet.id);
        setPets(remaining);
        setInspectedPet((cur) => (cur?.id === pet.id ? null : cur));
        if (settings.petId === pet.id) {
          const fallback = remaining.find((p) => p.id === 'orange') || remaining[0];
          if (fallback && engine) {
            const ok = await activatePetInEngine(engine, fallback);
            if (ok) setSettings((prev) => ({ ...prev, petId: fallback.id }));
          }
        }
        showToast(COPY[lang].admin.deletedToast);
      } catch (err) {
        if (err instanceof AdminAuthError) {
          setIsAdmin(false);
          setAdminModalOpen(true);
          showToast(COPY[lang].admin.sessionExpired);
        } else {
          showToast(err instanceof Error ? err.message : 'Delete failed');
        }
        throw err;
      }
    },
    [cloudEnabled, pets, settings.petId, engine, activatePetInEngine, lang, showToast],
  );

  const t = COPY[lang];

  return (
    <div className="flex min-h-dvh flex-col bg-[var(--bg-page)] text-[var(--text-primary)]">
      {/* Global Full-Viewport Rust WASM + WebGL2 Live Pet Cursor */}
      <PetOverlayCanvas
        engine={engine}
        settings={settings}
        controllerRef={controllerRef}
        onRestingChange={setIsResting}
        onWebGLError={setEngineError}
      />

      {/* Ultra-Clean Top Bar (single-row on desktop, clean 2-row on mobile so tabs never wrap or clip) */}
      <header className="sticky top-0 z-30 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)]/92 backdrop-blur-md">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-x-2 gap-y-2 px-4 py-2.5 sm:h-16 sm:flex-nowrap sm:gap-3 sm:px-8 sm:py-0">
          {/* Brand + Version */}
          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={() => setActiveTab('play')}
              className="flex shrink-0 items-center gap-2"
            >
              <PetStickerPreview engine={engine} pet={activePet} mode={0} sizePx={64} className="h-7 w-7 shrink-0" />
              <span className="whitespace-nowrap text-base font-extrabold tracking-tight text-[var(--text-primary)] sm:text-lg">
                PawCursor
              </span>
            </button>
            <a
              href={RELEASES_URL}
              target="_blank"
              rel="noreferrer"
              title={t.nav.versionTitle}
              className="inline-flex shrink-0 items-center rounded-full border border-[var(--border-hairline)] bg-[var(--bg-subtle)] px-2 py-0.5 text-[11px] font-semibold tabular-nums leading-none text-[var(--text-secondary)] transition-colors duration-150 hover:border-[var(--accent)] hover:text-[var(--accent)]"
            >
              {appVersion}
            </a>
          </div>

          {/* Center Segmented View Switcher: Play | Marketplace (drops to clean full-width row on mobile) */}
          <div
            role="tablist"
            aria-label="Views"
            className="order-3 grid w-full grid-cols-2 rounded-full bg-[var(--bg-subtle)] p-1 type-sm sm:order-none sm:inline-flex sm:w-auto sm:shrink-0"
          >
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'play'}
              onClick={() => setActiveTab('play')}
              className={`whitespace-nowrap rounded-full px-4 py-1 text-center font-semibold transition-colors duration-150 ${
                activeTab === 'play'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
              }`}
            >
              {t.nav.play}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'market'}
              onClick={() => setActiveTab('market')}
              className={`whitespace-nowrap rounded-full px-4 py-1 text-center font-semibold transition-colors duration-150 ${
                activeTab === 'market'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
              }`}
            >
              {t.nav.market}
            </button>
          </div>

          {/* Right Compact Actions: Share | Download ▾ | Lang */}
          <div className="flex shrink-0 items-center gap-1.5 type-sm sm:gap-2">
            <button
              type="button"
              disabled={!marketReady}
              onClick={() => setPublishOpen(true)}
              aria-label={t.nav.share}
              className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2.5 py-1.5 font-medium text-[var(--text-primary)] transition-colors duration-150 hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:border-[var(--border-hairline)] disabled:hover:text-[var(--text-primary)] sm:px-3.5"
            >
              <Plus className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">{t.nav.share}</span>
            </button>

            <div ref={downloadMenuRef} className="relative">
              <button
                type="button"
                onClick={() => setDownloadMenuOpen((v) => !v)}
                className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full bg-[var(--accent)] px-3 py-1.5 font-semibold text-white transition-colors duration-150 hover:bg-[var(--accent-hover)] sm:px-3.5"
              >
                <Download className="h-3.5 w-3.5" />
                <span className="hidden sm:inline">{t.nav.download}</span>
                <ChevronDown className="h-3.5 w-3.5" />
              </button>

              {downloadMenuOpen && (
                <div className="absolute right-0 mt-2 w-68 max-w-[calc(100vw-2rem)] overflow-hidden rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] py-1 shadow-xl">
                  <div className="border-b border-[var(--border-hairline)] px-3 py-2">
                    <div
                      role="group"
                      aria-label={t.nav.downloadRoute}
                      className="grid grid-cols-2 rounded-lg bg-[var(--bg-subtle)] p-0.5 text-xs"
                    >
                      <button
                        type="button"
                        aria-pressed={downloadChannel === 'mirror'}
                        onClick={() => setChannelOverride('mirror')}
                        className={`inline-flex items-center justify-center gap-1 rounded-md px-2 py-1 font-semibold transition-colors duration-150 ${
                          downloadChannel === 'mirror'
                            ? 'bg-[var(--bg-surface)] text-[var(--accent)] shadow-xs'
                            : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                        }`}
                      >
                        <Zap className="h-3 w-3 shrink-0" />
                        <span>{t.nav.channelMirror}</span>
                      </button>
                      <button
                        type="button"
                        aria-pressed={downloadChannel === 'direct'}
                        onClick={() => setChannelOverride('direct')}
                        className={`rounded-md px-2 py-1 font-semibold transition-colors duration-150 ${
                          downloadChannel === 'direct'
                            ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-xs'
                            : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                        }`}
                      >
                        {t.nav.channelDirect}
                      </button>
                    </div>
                    {downloadChannel === 'mirror' && activeMirrorNode && (
                      <div className="mt-1.5 flex items-center justify-between gap-2 px-0.5 text-[11px] text-[var(--text-secondary)]">
                        <span className="truncate">
                          {t.nav.mirrorNode}: {activeMirrorNode.host}
                        </span>
                        {MIRROR_NODES.length > 1 && (
                          <button
                            type="button"
                            onClick={() => setMirrorIndex((i) => (i + 1) % MIRROR_NODES.length)}
                            className="shrink-0 font-medium text-[var(--accent)] hover:text-[var(--accent-hover)]"
                          >
                            {t.nav.switchBackup}
                          </button>
                        )}
                      </div>
                    )}
                  </div>
                  <a
                    href={resolveDownloadUrl(MAC_ARM64_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadMacArm}
                  </a>
                  <a
                    href={resolveDownloadUrl(MAC_X64_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadMacIntel}
                  </a>
                  <a
                    href={resolveDownloadUrl(WIN_X64_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block border-t border-[var(--border-hairline)] px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadWinX64}
                  </a>
                  <a
                    href={resolveDownloadUrl(WIN_ARM64_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadWinArm}
                  </a>
                  <a
                    href={resolveDownloadUrl(LINUX_X64_APPIMAGE_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block border-t border-[var(--border-hairline)] px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadLinuxX64AppImage}
                  </a>
                  <a
                    href={resolveDownloadUrl(LINUX_X64_DEB_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadLinuxX64Deb}
                  </a>
                  <a
                    href={resolveDownloadUrl(LINUX_ARM64_APPIMAGE_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadLinuxArmAppImage}
                  </a>
                  <a
                    href={resolveDownloadUrl(LINUX_ARM64_DEB_URL, downloadChannel, mirrorIndex)}
                    onClick={() => setDownloadMenuOpen(false)}
                    className="block px-4 py-2 text-[var(--text-primary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)]"
                  >
                    {t.nav.downloadLinuxArmDeb}
                  </a>
                  <a
                    href={RELEASES_URL}
                    target="_blank"
                    rel="noreferrer"
                    onClick={() => setDownloadMenuOpen(false)}
                    className="flex items-center justify-between gap-2 border-t border-[var(--border-hairline)] px-4 py-2 text-[var(--text-secondary)] transition-colors duration-150 hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                  >
                    <span>{t.nav.releases}</span>
                    <span className="text-xs font-medium tabular-nums text-[var(--text-secondary)]">{appVersion}</span>
                  </a>
                </div>
              )}
            </div>

            <button
              type="button"
              onClick={() => setLang((l) => (l === 'zh' ? 'en' : 'zh'))}
              className="shrink-0 whitespace-nowrap rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2.5 py-1.5 font-medium text-[var(--text-secondary)] transition-colors duration-150 hover:text-[var(--text-primary)]"
            >
              {lang === 'zh' ? 'EN' : '中文'}
            </button>
          </div>
        </div>
      </header>

      {/* Main View */}
      <main className="flex-1">
        {activeTab === 'play' ? (
          <PlaygroundSection
            lang={lang}
            appVersion={appVersion}
            downloadChannel={downloadChannel}
            mirrorIndex={mirrorIndex}
            engine={engine}
            engineError={engineError}
            pets={pets}
            activePet={activePet}
            activeActions={activeActions}
            settings={settings}
            isResting={isResting}
            controllerRef={controllerRef}
            onSelectPet={handleSelectPet}
            onUpdateSettings={handleUpdateSettings}
          />
        ) : (
          <MarketplaceSection
            lang={lang}
            engine={engine}
            pets={pets}
            activePetId={activePet.id}
            likedIds={likedIds}
            isAdmin={isAdmin}
            onTryPet={handleSelectPet}
            onDownloadPet={handleDownloadPet}
            onToggleLike={handleToggleLike}
            onInspectPet={handleInspectPet}
            onDeletePet={handleDeletePet}
            onAdminLogout={() => {
              void handleAdminLogout();
            }}
          />
        )}
      </main>

      {/* Minimal 1-Line Footer */}
      <footer className="border-t border-[var(--border-hairline)] bg-[var(--bg-surface)]">
        <div className="mx-auto flex h-11 max-w-6xl items-center justify-between gap-3 px-4 type-sm text-[var(--text-secondary)] sm:gap-4 sm:px-8">
          <span className="truncate">
            {t.footer.attribution}{' '}
            <a
              href="https://www.catcursor.space"
              target="_blank"
              rel="noreferrer"
              className="font-medium text-[var(--text-primary)] underline decoration-[var(--border-strong)] underline-offset-4 hover:text-[var(--accent)]"
            >
              www.catcursor.space
            </a>
          </span>
          <div className="flex shrink-0 items-center gap-2.5 sm:gap-3">
            <a
              href={t.footer.nopeUrl}
              target="_blank"
              rel="noreferrer"
              aria-label={t.footer.nopeAriaLabel}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-page)] py-0.5 pl-1 pr-2.5 text-xs text-[var(--text-primary)] transition-colors duration-150 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent-hover)]"
            >
              <img
                src="/nope-icon.png"
                alt=""
                width={18}
                height={18}
                loading="lazy"
                decoding="async"
                className="h-[18px] w-[18px] shrink-0 rounded-[4px] ring-1 ring-black/8"
              />
              <span className="font-semibold">{t.footer.nopeName}</span>
              <span className="hidden font-normal text-[var(--text-secondary)] md:inline">
                · {t.footer.nopeTag}
              </span>
              <ArrowUpRight className="h-3 w-3 shrink-0 opacity-60" />
            </a>
            <span aria-hidden="true" className="h-3.5 w-px shrink-0 bg-[var(--border-hairline)]" />
            <a
              href={REPO_URL}
              target="_blank"
              rel="noreferrer"
              title={t.footer.github}
              aria-label={t.footer.github}
              className="inline-flex shrink-0 items-center gap-1.5 font-medium text-[var(--text-primary)] hover:text-[var(--accent)]"
            >
              <Github className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">{t.footer.github}</span>
            </a>
            <button
              type="button"
              onClick={() => setAdminModalOpen(true)}
              title={isAdmin ? t.footer.adminActive : t.footer.admin}
              aria-label={isAdmin ? t.footer.adminActive : t.footer.admin}
              className={`inline-flex shrink-0 items-center gap-1 rounded-full px-1.5 py-0.5 transition-colors duration-150 ${
                isAdmin
                  ? 'bg-[var(--success-soft)] px-2 font-medium text-[var(--success)]'
                  : 'text-[var(--text-secondary)]/55 hover:text-[var(--text-primary)]'
              }`}
            >
              {isAdmin ? (
                <>
                  <ShieldCheck className="h-3.5 w-3.5" />
                  <span className="text-xs">{t.footer.adminActive}</span>
                </>
              ) : (
                <Shield className="h-3.5 w-3.5" />
              )}
            </button>
          </div>
        </div>
      </footer>

      {/* On-Demand Pet Detail Modal */}
      <PetDetailModal
        lang={lang}
        engine={engine}
        pet={inspectedPet}
        isAdmin={isAdmin}
        initialEditMode={inspectEditMode}
        onClose={() => {
          setInspectedPet(null);
          setInspectEditMode(false);
        }}
        onTryPet={handleSelectPet}
        onDownloadPet={handleDownloadPet}
        onUpdatePet={handleUpdatePet}
        onDeletePet={handleDeletePet}
      />

      {/* Admin Unlock / Status Modal */}
      <AdminAuthModal
        open={adminModalOpen}
        lang={lang}
        cloudEnabled={cloudEnabled}
        adminConfigured={adminConfigured}
        isAdmin={isAdmin}
        onClose={() => setAdminModalOpen(false)}
        onUnlock={handleAdminUnlock}
        onLogout={handleAdminLogout}
      />

      {/* On-Demand Publish & Validator Modal */}
      <CreatorStudioSection
        open={publishOpen}
        lang={lang}
        engine={engine}
        cloudEnabled={cloudEnabled}
        onClose={() => setPublishOpen(false)}
        onTryDraft={handleSelectPet}
        onPublished={handlePublished}
      />

      {toast && (
        <div
          role="status"
          className="fixed bottom-20 left-1/2 z-40 -translate-x-1/2 rounded-full bg-[var(--text-primary)] px-4 py-2 type-sm font-medium text-white shadow-lg"
        >
          {toast}
        </div>
      )}
    </div>
  );
}
