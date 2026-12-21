<script lang="ts">
    import SpeedTest from '@cloudflare/speedtest';
    import {onMount} from 'svelte';
    import {dark} from '@clerk/themes';
    import {
        API_BASE,
        getClerk,
        getToken,
        initClerk,
        installAuthFetch,
        isSignedIn,
        openSignIn
    } from '#lib/clerk.js';

    type Step = 'idle' | 'measuring' | 'finished';
    type Phase = 'latency' | 'download' | 'upload' | string | null;

    let signedIn = $state(false);
    let clerkReady = $state(false);
    let clerkMisconfigured = $state(false);
    let testsLeft = $state<number | null>(null);
    let userButtonEl = $state<HTMLDivElement | null>(null);

    function syncAuth() {
        signedIn = isSignedIn();
        if (!signedIn) testsLeft = null;
    }

    onMount(() => {
        initClerk(syncAuth)
            .then((instance) => {
                clerkReady = true;
                clerkMisconfigured = instance == null;
                syncAuth();
            })
            .catch((e) => {
                clerkReady = true;
                clerkMisconfigured = true;
                error = `Auth failed to load: ${String(e)}`;
            });
    });

    $effect(() => {
        if (!signedIn || !userButtonEl) return;
        const instance = getClerk();
        if (!instance) return;
        const el = userButtonEl;
        instance.mountUserButton(el, {appearance: {baseTheme: dark}});
        return () => {
            try {
                instance.unmountUserButton(el);
            } catch {
                /* already gone */
            }
        };
    });

    let step = $state<Step>('idle');
    let status = $state('');
    let error = $state<string | null>(null);
    let activePhase = $state<Phase>(null);

    let download = $state<number | null>(null);
    let upload = $state<number | null>(null);
    let ping = $state<number | null>(null);
    let jitter = $state<number | null>(null);


    type Stage = 'ping' | 'jitter' | 'download' | 'upload' | 'summary';
    let stage = $state<Stage | null>(null);

    let displayDownload = $state(0);
    let displayUpload = $state(0);
    let dlAnim = 0;
    let ulAnim = 0;

    let jitterPhase = $state<'wait' | 'rolling' | 'done'>('wait');

    const HOLD_MS: Record<Exclude<Stage, 'summary'>, number> = {
        ping: 1800,
        jitter: 2600,
        download: 1800,
        upload: 1800
    };

    function enterStage(next: Stage) {
        stage = next;
        if (next === 'download') {
            dlAnim = 0;
            displayDownload = 0;
        }
        if (next === 'upload') {
            ulAnim = 0;
            displayUpload = 0;
        }
    }

    function advanceStage() {
        if (stage === 'ping') enterStage('jitter');
        else if (stage === 'jitter') enterStage('download');
        else if (stage === 'download') enterStage('upload');
        else if (stage === 'upload') stage = 'summary';
    }

    $effect(() => {
        const s = stage;
        if (!s || s === 'summary') return;
        const v = s === 'ping' ? ping : s === 'jitter' ? jitter : s === 'download' ? download : upload;
        if (v == null && step !== 'finished') return;
        const t = setTimeout(advanceStage, HOLD_MS[s]);
        return () => clearTimeout(t);
    });

    $effect(() => {
        if (stage !== 'jitter') return;
        jitterPhase = 'wait';
        const t1 = setTimeout(() => (jitterPhase = 'rolling'), 450);
        const t2 = setTimeout(() => (jitterPhase = 'done'), 1500);
        return () => {
            clearTimeout(t1);
            clearTimeout(t2);
        };
    });

    $effect(() => {
        if (stage !== 'download' || download == null) return;
        const target = download;
        const from = dlAnim;
        const t0 = performance.now();
        let raf = 0;
        const tick = (t: number) => {
            const p = Math.min(1, (t - t0) / 900);
            const e = 1 - Math.pow(1 - p, 3);
            dlAnim = from + (target - from) * e;
            displayDownload = dlAnim;
            if (p < 1) raf = requestAnimationFrame(tick);
        };
        raf = requestAnimationFrame(tick);
        return () => cancelAnimationFrame(raf);
    });

    $effect(() => {
        if (stage !== 'upload' || upload == null) return;
        const target = upload;
        const from = ulAnim;
        const t0 = performance.now();
        let raf = 0;
        const tick = (t: number) => {
            const p = Math.min(1, (t - t0) / 900);
            const e = 1 - Math.pow(1 - p, 3);
            ulAnim = from + (target - from) * e;
            displayUpload = ulAnim;
            if (p < 1) raf = requestAnimationFrame(tick);
        };
        raf = requestAnimationFrame(tick);
        return () => cancelAnimationFrame(raf);
    });

    let heading = $derived.by(() => {
        if (stage === 'ping') return ping != null ? `Ping stopped — ${fmtMs(ping)} ms before the finish` : 'Checking ping…';
        if (stage === 'jitter') return jitter != null ? `Jitter — ${fmtMs(jitter)} ms` : 'Checking jitter…';
        if (stage === 'download') return download != null ? `Download — ${fmtSpeed(download)} Mbit/s` : 'Measuring download…';
        if (stage === 'upload') return upload != null ? `Upload — ${fmtSpeed(upload)} Mbit/s` : 'Measuring upload…';
        if (stage === 'summary') return 'Ready';
        return status;
    });

    const SPEED_FULL_MBPS = 1000;

    function flaskFill(mbps: number | null): number {
        if (mbps == null || mbps <= 0) return 0;
        return Math.min(100, Math.sqrt(mbps / SPEED_FULL_MBPS) * 100);
    }

    function carPos(ms: number | null, refMs: number): number {
        if (ms == null) return 8;
        return 92 - Math.min(84, Math.sqrt(Math.max(0, ms) / refMs) * 84);
    }

    const PING_REF_MS = 250;
    const JITTER_REF_MS = 60;

    function fmtSpeed(v: number | null): string {
        if (v == null) return '—';
        return v >= 100 ? v.toFixed(0) : v.toFixed(1);
    }

    function fmtMs(v: number | null): string {
        if (v == null) return '—';
        return v >= 100 ? v.toFixed(0) : v.toFixed(1);
    }

    // Final cards: keep big values inside the frame by widening the unit
    // (1200 Mbit/s -> "1.20 Gbit/s") and dropping decimals as numbers grow.
    function fmtSpeedParts(v: number | null): { text: string; unit: string } {
        if (v == null) return { text: '—', unit: 'Mbit/s' };
        if (v >= 1000) return { text: (v / 1000).toFixed(2), unit: 'Gbit/s' };
        if (v >= 100) return { text: v.toFixed(0), unit: 'Mbit/s' };
        if (v >= 10) return { text: v.toFixed(1), unit: 'Mbit/s' };
        return { text: v.toFixed(2), unit: 'Mbit/s' };
    }

    // --- Personal bests (backend, per Clerk user) --------------------------
    // POST /result compares the finished run against best_results on the
    // server and returns which metrics just became new records (BEST badges).
    // The first run only sets the baseline: all flags false.
    type MetricVals = { download: number | null; upload: number | null; ping: number | null; jitter: number | null };
    let bestFlags = $state({ download: false, upload: false, ping: false, jitter: false });
    let allBest = $state(false);

    async function evaluateBests(vals: MetricVals) {
        try {
            const token = await getToken();
            if (!token) return;
            const res = await fetch(`${API_BASE}/result`, {
                method: 'POST',
                headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
                body: JSON.stringify({
                    download_mbps: vals.download,
                    upload_mbps: vals.upload,
                    ping_ms: vals.ping,
                    jitter_ms: vals.jitter
                })
            });
            if (!res.ok) return;
            const data = await res.json().catch(() => null);
            if (data?.flags) {
                bestFlags = {
                    download: !!data.flags.download,
                    upload: !!data.flags.upload,
                    ping: !!data.flags.ping,
                    jitter: !!data.flags.jitter
                };
                allBest = !!data.all_best;
            }
        } catch { /* badges are cosmetic; ignore */ }
    }

    function gaugePoint(cx: number, cy: number, r: number, deg: number) {
        const a = (deg * Math.PI) / 180;
        return { x: cx + r * Math.sin(a), y: cy - r * Math.cos(a) };
    }
    function gaugeArc(cx: number, cy: number, r: number, a1: number, a2: number): string {
        const p1 = gaugePoint(cx, cy, r, a1);
        const p2 = gaugePoint(cx, cy, r, a2);
        return `M ${p1.x.toFixed(1)} ${p1.y.toFixed(1)} A ${r} ${r} 0 ${(a2 - a1) > 180 ? 1 : 0} 1 ${p2.x.toFixed(1)} ${p2.y.toFixed(1)}`;
    }
    const GAUGE_TICKS = Array.from({ length: 13 }, (_, i) => i * 20).map((v) => {
        const ang = -120 + v;
        const major = v % 60 === 0;
        const inner = gaugePoint(130, 118, major ? 84 : 88, ang);
        const outer = gaugePoint(130, 118, 96, ang);
        const label = gaugePoint(130, 118, 68, ang);
        return { v, x1: inner.x, y1: inner.y, x2: outer.x, y2: outer.y, lx: label.x, ly: label.y, major };
    });

    function phaseStatus(type: string): string {
        if (type === 'latency') return 'Checking ping…';
        if (type === 'download') return 'Measuring download…';
        if (type === 'upload') return 'Measuring upload…';
        return `Checking ${type}…`;
    }

    async function start() {
        if (!getClerk()?.user) {
            openSignIn();
            return;
        }
        error = null;
        status = 'Starting…';

        try {
            const token = await getToken();
            if (!token) throw new Error('No active session — please sign in again.');
            const res = await fetch(`${API_BASE}/start`, {
                method: 'POST',
                headers: {Authorization: `Bearer ${token}`}
            });
            if (res.status === 429) {
                error = 'Daily limit reached: 10 speed tests per day. Come back tomorrow.';
                return;
            }
            if (res.status === 401 || res.status === 403) {
                error = 'Session expired — please sign in again.';
                openSignIn();
                return;
            }
            if (!res.ok) throw new Error(`Server error (${res.status}) while starting the test.`);
            const data = (await res.json().catch(() => null)) as { left?: number } | null;
            if (typeof data?.left === 'number') testsLeft = data.left;
        } catch (e) {
            error = e instanceof Error ? e.message : String(e);
            return;
        }

        installAuthFetch();

        step = 'measuring';
        activePhase = 'latency'; // first configured measurement

        download = null;
        jitter = null;
        ping = null;
        upload = null;
        dlAnim = 0;
        ulAnim = 0;
        displayDownload = 0;
        displayUpload = 0;
        jitterPhase = 'wait';
        bestFlags = { download: false, upload: false, ping: false, jitter: false };
        allBest = false;
        enterStage('ping');

        const engine = new SpeedTest({
            autoStart: true,
            measurementTargets: [API_BASE],
            measurementDownloadPath: '/download',
            measurementUploadPath: '/upload',
            measurements: [
                {type: 'latency', numPackets: 10},
                {type: 'download', bytes: 1_000_000, count: 5},
                {type: 'download', bytes: 10_000_000, count: 5},
                {type: 'upload', bytes: 1_000_000, count: 5},
                {type: 'upload', bytes: 5_000_000, count: 5}
            ]
        });

        engine.onPhaseChange = ({measurement}) => {
            activePhase = measurement.type;
            status = phaseStatus(measurement.type);
        };

        engine.onResultsChange = ({type}) => {
            activePhase = type;
            status = phaseStatus(type);
            const s = engine.results.getSummary();
            if (s.latency != null) ping = s.latency;
            if (s.download != null) download = s.download / 1_000_000; // bps -> Mbps
            if (s.upload != null) upload = s.upload / 1_000_000; // bps -> Mbps
            if (s.jitter != null) jitter = s.jitter;
        };

        engine.onFinish = (result) => {
            const s = result.getSummary();
            ping = s.latency ?? ping;
            jitter = s.jitter ?? jitter;
            download = s.download != null ? s.download / 1_000_000 : download;
            upload = s.upload != null ? s.upload / 1_000_000 : upload;
            void evaluateBests({ download, upload, ping, jitter });
            activePhase = null;
            status = 'Ready';
            step = 'finished';
        };

        engine.onError = (err) => {
            error = String(err);
            activePhase = null;
            stage = null;
            step = 'idle';
        };
    }
</script>

{#snippet flaskCard(title: string, value: number | null, isLive: boolean, highlighted: boolean, uid: string)}
    <div class="anim-card p-4 {highlighted || isLive ? 'is-active' : ''} {isLive ? 'is-live' : ''}">
        <div class="mb-1 flex items-start justify-between gap-2">
            <div>
                <div class="kicker">{title}</div>
                <div class="value font-tektur">
                    {fmtSpeed(value)}<span class="unit">Mbit/s</span>
                </div>
            </div>
            {#if isLive}
                <span class="live-badge"><span class="live-dot"></span>testing</span>
            {:else if value != null && !highlighted}
                <span class="done-badge">done</span>
            {/if}
        </div>

        <svg class="flask-svg" viewBox="0 0 120 150" role="img" aria-label="{title} flask">
            <defs>
                <linearGradient id="liquid-{uid}" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stop-color="#ff595e"/>
                    <stop offset="45%" stop-color="#e10600"/>
                    <stop offset="100%" stop-color="#8d0801"/>
                </linearGradient>
                <clipPath id="flask-clip-{uid}">
                    <path d="M48 10 H72 V48 L106 128 Q106 136 98 136 H22 Q14 136 14 128 L48 48 Z"/>
                </clipPath>
            </defs>

            <line class="pour" x1="60" y1="0" x2="60" y2="12"/>

            <g clip-path="url(#flask-clip-{uid})">
                <rect x="0" y="0" width="120" height="150" fill="#0d0f12"/>
                <g class="liquid" style="transform: translateY({((100 - flaskFill(value)) / 100) * 110}px)">
                    <path
                            class="wave-move"
                            fill="url(#liquid-{uid})"
                            d="M-48 34 q12 -7 24 0 t24 0 t24 0 t24 0 t24 0 t24 0 t24 0 t24 0 t24 0 t24 0 L192 140 L-48 140 Z"
                    />
                    <circle class="bubble" cx="38" cy="122" r="3" style="animation-delay: 0s"/>
                    <circle class="bubble" cx="55" cy="127" r="2.2" style="animation-delay: .45s"/>
                    <circle class="bubble" cx="70" cy="121" r="3.4" style="animation-delay: .9s"/>
                    <circle class="bubble" cx="47" cy="119" r="1.8" style="animation-delay: .2s"/>
                    <circle class="bubble" cx="82" cy="125" r="2.4" style="animation-delay: 1.3s"/>
                    <circle class="bubble" cx="62" cy="116" r="1.6" style="animation-delay: 1.6s"/>
                </g>
            </g>

            <g class="ticks" stroke="rgba(255,255,255,.45)" stroke-width="2">
                <line x1="88" y1="109" x2="99" y2="109"/>
                <line x1="74" y1="82" x2="86" y2="82"/>
                <line x1="62" y1="55" x2="73" y2="55"/>
            </g>

            <path
                    d="M48 10 H72 V48 L106 128 Q106 136 98 136 H22 Q14 136 14 128 L48 48 Z"
                    fill="none"
                    stroke="#ff3b3b"
                    stroke-width="3"
                    stroke-linejoin="round"
            />
            <line x1="42" y1="10" x2="78" y2="10" stroke="#ff3b3b" stroke-width="4" stroke-linecap="round"/>
            <path d="M44 56 L22 118" stroke="rgba(255,255,255,.18)" stroke-width="4" stroke-linecap="round"
                  fill="none"/>
        </svg>

        <div class="caption">{flaskFill(value).toFixed(0)}% full · full flask = 1 Gbit/s</div>
    </div>
{/snippet}

{#snippet roadCard(title: string, value: number | null, posValue: number | null, loopDriving: boolean, drivingVisuals: boolean, refMs: number, jittery: boolean)}
    <div
            class="anim-card road-card p-4 sm:col-span-2 {loopDriving ? 'is-looping' : ''} {drivingVisuals ? 'is-driving' : ''} {!drivingVisuals && posValue != null ? 'is-stopped' : ''} {jittery ? 'is-jittery' : ''}"
    >
        <div class="mb-1 flex items-start justify-between gap-2">
            <div>
                <div class="kicker">{title}</div>
                <div class="value font-tektur">{fmtMs(value)}<span class="unit">ms</span></div>
            </div>
            {#if drivingVisuals}
                <span class="live-badge"><span class="live-dot"></span>driving</span>
            {:else if value != null}
                <span class="done-badge">stopped</span>
            {/if}
        </div>

        <div class="road" aria-hidden="true">
            <div class="start-line"></div>
            <div class="dashes"></div>

            {#if !drivingVisuals && posValue != null}
                <div class="remaining" style="left: calc({carPos(posValue, refMs)}% + 34px); right: 27px"></div>
            {/if}

            <div class="finish-flag"><span>FINISH</span></div>

            <div class="car-wrap" style="left: {carPos(posValue, refMs)}%">
                <svg class="car-svg" viewBox="0 0 120 46">
                    <ellipse cx="60" cy="41" rx="52" ry="3.5" fill="rgba(0,0,0,.55)"/>
                    <path d="M3 11 H19 L17 16 H5 Z" fill="#111114"/>
                    <rect x="8" y="15" width="4" height="7" fill="#111114"/>
                    <path
                            d="M4 30 L9 18 Q11 14 18 13 L36 11 L48 3 Q51 1 58 1 L68 1 Q75 1 79 5 L90 12 L104 15 Q113 17 115 25 L115 31 Q115 35 110 35 L88 35 A13 13 0 0 0 62 35 L44 35 A13 13 0 0 0 18 35 L10 35 Q4 35 4 30 Z"
                            fill="#d90429"
                            stroke="#070708"
                            stroke-width="1.5"
                    />
                    <path d="M42 11 L52 4.5 L60 4.5 L60 11 Z" fill="#14171f"/>
                    <path d="M63 4.5 L69 4.5 L79 11 L63 11 Z" fill="#14171f"/>
                    <path d="M6 25 H114" stroke="#111114" stroke-width="3.5" opacity=".85"/>
                    <rect class="brake" x="5" y="21" width="7" height="4" rx="2" fill="#6d0d14"/>
                    <rect x="108" y="21" width="7" height="4" rx="2" fill="#f1fa8c" opacity=".9"/>
                    <g class="wheel" transform="translate(31 35)">
                        <circle r="10" fill="#0a0a0b" stroke="#333338" stroke-width="2"/>
                        <path d="M-8 0 H8 M0 -8 V8" stroke="#e10600" stroke-width="2.5"/>
                        <circle r="2.6" fill="#e10600"/>
                    </g>
                    <g class="wheel" transform="translate(75 35)">
                        <circle r="10" fill="#0a0a0b" stroke="#333338" stroke-width="2"/>
                        <path d="M-8 0 H8 M0 -8 V8" stroke="#e10600" stroke-width="2.5"/>
                        <circle r="2.6" fill="#e10600"/>
                    </g>
                </svg>
            </div>
        </div>

        <div class="caption">
            {#if drivingVisuals}
                Car is on its way — it stops short of the finish by the measured delay.
            {:else if posValue != null}
                Stopped <b class="text-red-400">{fmtMs(value)} ms</b> before the finish.
            {:else}
                Waiting at the start line…
            {/if}
        </div>
    </div>
{/snippet}

{#snippet finalCard(title: string, text: string, unit: string, best: boolean)}
    <hc-section tone="wash" compact class="final-card relative block min-w-0 rounded-xl border-2 p-3 {best ? 'final-best' : ''}">
        {#if best}
            <span class="best-badge">BEST</span>
        {/if}
        <div class="kicker">{title}</div>
        <div class="final-value font-tektur">
            <span>{text}</span><span class="unit">{unit}</span>
        </div>
    </hc-section>
{/snippet}

{#snippet speedometer()}
    <div class="gauge-wrap anim-card is-active w-full p-4 text-center">
        <div class="kicker">All 4 results are personal bests</div>
        <svg class="gauge-svg mx-auto" viewBox="0 0 260 175" role="img" aria-label="Speedometer breaking past maximum">
            <path d={gaugeArc(130, 118, 96, -120, 120)} fill="none" stroke="#26272e" stroke-width="10" stroke-linecap="round"/>
            <path d={gaugeArc(130, 118, 96, 84, 120)} fill="none" stroke="#e10600" stroke-width="10" stroke-linecap="round"/>
            {#each GAUGE_TICKS as tick}
                <line x1={tick.x1} y1={tick.y1} x2={tick.x2} y2={tick.y2} stroke={tick.major ? '#e5e7eb' : '#6b7280'} stroke-width={tick.major ? 2.5 : 1.5}/>
                {#if tick.major}
                    <text x={tick.lx} y={tick.ly} fill="#fca5a5" font-size="11" font-weight="700" text-anchor="middle" dominant-baseline="middle">{tick.v}{tick.v === 240 ? '+' : ''}</text>
                {/if}
            {/each}
            <g class="needle-sweep">
                <g class="needle-tremble">
                    <path d="M126 118 L130 34 L134 118 Z" fill="#ff2e3e"/>
                </g>
            </g>
            <circle cx="130" cy="118" r="9" fill="#111114" stroke="#e10600" stroke-width="2.5"/>
            <g class="cracks" fill="none" stroke="rgba(255,255,255,.85)" stroke-width="1.6" stroke-linejoin="round">
                <path d="M133 115 L112 86 L124 64 L98 36"/>
                <path d="M135 113 L166 88 L156 58 L190 26"/>
                <path d="M137 120 L182 116 L216 104"/>
                <path d="M130 112 L128 74 L114 48"/>
            </g>
        </svg>
        <div class="font-tektur text-lg font-bold tracking-widest text-red-400">240+ MAXED OUT</div>
    </div>
{/snippet}

<div class="flex min-h-screen flex-col bg-[#171a21] text-white gap-4">
    <hc-section tone="grid">
        <div class="flex min-h-screen flex-col justify-between">
            <header class="grid grid-cols-[1fr_auto_1fr] items-center px-4 py-6">
                <div></div>
                <h1 class="font-tektur text-base font-bold tracking-widest">
                    S<span class="text-red-600">sss</span>peed
                </h1>
            </header>

            <main class="flex flex-1 items-center justify-center px-3 py-6">
                <div class="flex w-full max-w-2xl flex-col items-center">
                    <h2 class="mb-4 text-xl">{heading}</h2>

                    {#if error != null}
                        <hc-callout tone="danger" heading="Oops, there is a problem" class="mb-4 block w-full min-w-0 wrap-anywhere">
                            <span class="wrap-break-word">{error}</span>
                        </hc-callout>
                    {/if}

                    <div class="w-full {stage === 'download' || stage === 'upload' ? 'max-w-sm' : 'max-w-2xl'}">
                        {#if stage === 'ping'}
                            {@render roadCard('Ping', ping, ping, activePhase === 'latency', activePhase === 'latency', PING_REF_MS, false)}
                        {:else if stage === 'jitter'}
                            {@render roadCard('Jitter', jitter, jitterPhase === 'wait' ? null : jitter, false, jitterPhase !== 'done', JITTER_REF_MS, true)}
                        {:else if stage === 'download'}
                            {@render flaskCard('Download', displayDownload, activePhase === 'download', true, 'down')}
                        {:else if stage === 'upload'}
                            {@render flaskCard('Upload', displayUpload, activePhase === 'upload', true, 'up')}
                        {:else if stage === 'summary'}
                            <!-- Final: plain result cards (animations live only during the test) -->
                            <div class="flex w-full flex-col items-center gap-4">
                                {#if allBest}
                                    {@render speedometer()}
                                {/if}
                                <div class="grid w-full max-w-lg grid-cols-2 gap-3">
                                    {@render finalCard('Download', fmtSpeedParts(download).text, fmtSpeedParts(download).unit, bestFlags.download)}
                                    {@render finalCard('Upload', fmtSpeedParts(upload).text, fmtSpeedParts(upload).unit, bestFlags.upload)}
                                    {@render finalCard('Ping', fmtMs(ping), 'ms', bestFlags.ping)}
                                    {@render finalCard('Jitter', fmtMs(jitter), 'ms', bestFlags.jitter)}
                                </div>
                            </div>
                        {/if}
                    </div>

                    {#if stage === 'summary' || (step === 'idle' && stage == null)}
                        {#if signedIn}
                            <div class="mt-4 text-sm text-neutral-400">
                                {stage === 'summary' ? 'Run it again?' : 'Press the button to start'}
                            </div>
                            <hc-button class="mt-2 p-3" onclick={start}>
                                {stage === 'summary' ? 'Rerun' : 'Start'}
                            </hc-button>
                        {:else}
                            <div class="mt-4 text-sm text-neutral-400">Sign in to run a speed test</div>
                            <button
                                    type="button"
                                    class="mt-2 rounded-full border border-red-800 bg-red-950/70 px-5 py-2 text-sm font-bold text-red-200 transition hover:bg-red-900/80 disabled:cursor-not-allowed disabled:opacity-40"
                                    onclick={openSignIn}
                                    disabled={clerkMisconfigured}
                            >
                                Sign in
                            </button>
                        {/if}
                    {:else if stage != null}
                        <div class="mt-6 text-sm text-neutral-400">Measuring…</div>
                    {/if}

                    {#if testsLeft != null}
                        <div class="mt-3 text-xs text-neutral-400">
                            Tests left today: <b class="text-red-400">{testsLeft}</b> / 10
                        </div>
                    {/if}
                </div>
            </main>

            <footer class="mb-3 flex items-center justify-center rounded-xl bg-[#0f1012] p-5 text-sm mt-4">
                Ssspeed. All rights reserved.
            </footer>
        </div>
    </hc-section>
</div>

<style>
    .anim-card {
        border-radius: 20px;
        border: 1px solid rgba(255, 59, 59, 0.22);
        background: linear-gradient(180deg, #14161c 0%, #0c0d10 100%);
        box-shadow: 0 10px 30px rgba(0, 0, 0, 0.35);
        transition: border-color 0.3s ease, box-shadow 0.3s ease;
    }

    .anim-card.is-active,
    .anim-card.is-driving {
        border-color: rgba(255, 59, 59, 0.75);
        box-shadow: 0 0 0 1px rgba(255, 59, 59, 0.35), 0 12px 40px rgba(225, 6, 0, 0.22);
    }

    .kicker {
        font-size: 0.72rem;
        font-weight: 700;
        letter-spacing: 0.14em;
        text-transform: uppercase;
        color: #f87171;
    }

    .value {
        font-size: 1.9rem;
        font-weight: 700;
        line-height: 1.15;
        color: #fff;
    }

    .value .unit {
        margin-left: 0.35rem;
        font-size: 0.8rem;
        font-weight: 600;
        color: #ef4444;
    }

    .caption {
        margin-top: 0.35rem;
        font-size: 0.75rem;
        color: #9ca3af;
    }

    .live-badge,
    .done-badge {
        display: inline-flex;
        align-items: center;
        gap: 0.4rem;
        flex: none;
        border-radius: 999px;
        padding: 0.2rem 0.6rem;
        font-size: 0.65rem;
        font-weight: 700;
        letter-spacing: 0.1em;
        text-transform: uppercase;
    }

    .live-badge {
        color: #fecdd3;
        background: rgba(225, 6, 0, 0.18);
        border: 1px solid rgba(255, 59, 59, 0.5);
    }

    .done-badge {
        color: #fca5a5;
        background: rgba(0, 0, 0, 0.45);
        border: 1px solid rgba(255, 59, 59, 0.3);
    }

    .live-dot {
        width: 7px;
        height: 7px;
        border-radius: 999px;
        background: #ff2233;
        animation: pulse-dot 0.9s ease-in-out infinite;
    }

    @keyframes pulse-dot {
        0%, 100% {
            opacity: 1;
            transform: scale(1);
        }
        50% {
            opacity: 0.35;
            transform: scale(0.7);
        }
    }

    .flask-svg {
        display: block;
        width: 128px;
        height: 160px;
        margin: 0.25rem auto 0;
        overflow: visible;
    }

    .liquid {
        transition: transform 0.8s cubic-bezier(0.22, 1, 0.36, 1);
    }

    .wave-move {
        animation: wave-slide 1.6s linear infinite;
    }

    @keyframes wave-slide {
        to {
            transform: translateX(-48px);
        }
    }

    .bubble {
        fill: #ffd6d8;
        opacity: 0;
    }

    .is-live .bubble {
        animation: bubble-rise 1.8s ease-in infinite;
    }

    @keyframes bubble-rise {
        0% {
            transform: translateY(0);
            opacity: 0;
        }
        15% {
            opacity: 0.9;
        }
        100% {
            transform: translateY(-52px);
            opacity: 0;
        }
    }

    .pour {
        stroke: #ff3b3b;
        stroke-width: 4;
        stroke-linecap: round;
        stroke-dasharray: 4 3;
        opacity: 0;
    }

    .is-live .pour {
        opacity: 1;
        animation: pour-flow 0.35s linear infinite;
    }

    @keyframes pour-flow {
        to {
            stroke-dashoffset: -7;
        }
    }

    .road {
        position: relative;
        height: 96px;
        margin-top: 0.4rem;
        overflow: hidden;
        border-radius: 14px;
        border: 1px solid #26272e;
        background: linear-gradient(180deg, #1b1d24 0%, #101114 58%, #0a0a0c 58%, #121317 100%);
    }

    .dashes {
        position: absolute;
        left: 0;
        right: 0;
        bottom: 15px;
        height: 6px;
        background: repeating-linear-gradient(90deg, #e10600 0 26px, transparent 26px 52px);
        opacity: 0.85;
    }

    .is-driving .dashes {
        animation: road-move 0.45s linear infinite;
    }

    @keyframes road-move {
        to {
            background-position-x: -52px;
        }
    }

    .start-line {
        position: absolute;
        left: 7px;
        top: 6px;
        bottom: 8px;
        width: 7px;
        opacity: 0.55;
        background: repeating-conic-gradient(#e5e5e5 0% 25%, #111 0% 50%);
        background-size: 7px 7px;
    }

    .finish-flag {
        position: absolute;
        right: 10px;
        top: 18px;
        bottom: 6px;
        width: 14px;
        border: 1px solid #000;
        background: repeating-conic-gradient(#f5f5f5 0% 25%, #111 0% 50%);
        background-size: 14px 14px;
    }

    .finish-flag span {
        position: absolute;
        right: 0;
        top: -13px;
        font-size: 8px;
        font-weight: 800;
        letter-spacing: 0.12em;
        color: #fca5a5;
        white-space: nowrap;
    }

    .remaining {
        position: absolute;
        bottom: 40px;
        height: 3px;
        background: repeating-linear-gradient(90deg, rgba(255, 60, 70, 0.95) 0 8px, transparent 8px 16px);
    }

    .is-stopped .remaining {
        animation: remaining-pulse 1.4s ease-in-out infinite;
    }

    @keyframes remaining-pulse {
        0%, 100% {
            opacity: 1;
        }
        50% {
            opacity: 0.4;
        }
    }

    .car-wrap {
        position: absolute;
        bottom: 9px;
        width: 78px;
        transform: translateX(-50%);
        transition: left 1s cubic-bezier(0.16, 1, 0.3, 1);
        z-index: 3;
    }

    .is-looping .car-wrap {
        animation: car-drive 1.15s ease-in-out infinite alternate;
    }

    @keyframes car-drive {
        from {
            left: 7%;
        }
        to {
            left: 86%;
        }
    }

    .car-svg {
        display: block;
        width: 100%;
        height: auto;
        overflow: visible;
    }

    .is-driving .car-svg {
        animation: car-bob 0.18s ease-in-out infinite alternate;
    }

    @keyframes car-bob {
        from {
            transform: translateY(0);
        }
        to {
            transform: translateY(-1.5px);
        }
    }

    .is-jittery.is-driving .car-svg {
        animation: car-shake 0.28s steps(2, end) infinite;
    }

    @keyframes car-shake {
        0% {
            transform: translate(0, 0) rotate(0deg);
        }
        50% {
            transform: translate(1.5px, -2px) rotate(-1.2deg);
        }
        100% {
            transform: translate(-1.5px, 0) rotate(1deg);
        }
    }

    .wheel {
        transform-box: fill-box;
        transform-origin: center;
    }

    .is-driving .wheel {
        animation: wheel-spin 0.45s linear infinite;
    }

    @keyframes wheel-spin {
        to {
            transform: rotate(360deg);
        }
    }

    .is-stopped .brake {
        fill: #ff2e3e;
        filter: drop-shadow(0 0 5px rgba(255, 46, 62, 0.9));
    }

    /* --- Final result cards + BEST ------------------------------------- */
    .final-card {
        border-color: #4b5563;
    }
    .final-card.final-best {
        border-color: #e10600;
        box-shadow: 0 0 0 1px rgba(225, 6, 0, 0.55), 0 10px 34px rgba(225, 6, 0, 0.28);
    }
    .best-badge {
        position: absolute;
        top: -11px;
        right: 10px;
        border-radius: 999px;
        background: #e10600;
        color: #fff;
        padding: 2px 10px;
        font-size: 10px;
        font-weight: 800;
        letter-spacing: 0.14em;
        box-shadow: 0 4px 14px rgba(225, 6, 0, 0.5);
    }
    .final-value {
        display: flex;
        align-items: baseline;
        justify-content: center;
        gap: 0.35rem;
        white-space: nowrap;
        font-size: clamp(1.35rem, 6vw, 2rem);
        font-weight: 700;
        line-height: 1.2;
        color: #fff;
    }
    .final-value .unit {
        font-size: 0.75rem;
        font-weight: 600;
        color: #ef4444;
    }
    .final-card .kicker {
        text-align: center;
    }

    /* --- All-best speedometer: needle punches past the end of the dial -- */
    .gauge-svg {
        width: 280px;
        max-width: 100%;
        height: auto;
        overflow: visible;
    }
    .needle-sweep,
    .needle-tremble {
        transform-box: view-box;
        transform-origin: 130px 118px;
    }
    .needle-sweep {
        animation: needle-break 1.6s cubic-bezier(0.25, 0.8, 0.35, 1) forwards;
    }
    @keyframes needle-break {
        0% { transform: rotate(-120deg); }
        38% { transform: rotate(72deg); }
        55% { transform: rotate(118deg); }
        68% { transform: rotate(143deg); }
        78% { transform: rotate(127deg); }
        88% { transform: rotate(138deg); }
        100% { transform: rotate(131deg); }
    }
    .needle-tremble {
        animation: needle-tremble 0.14s ease-in-out 1.6s infinite alternate;
    }
    @keyframes needle-tremble {
        from { transform: rotate(-1.8deg); }
        to { transform: rotate(1.8deg); }
    }
    .cracks {
        opacity: 0;
        animation: crack-in 0.25s ease-out 1.05s forwards;
    }
    @keyframes crack-in {
        to { opacity: 1; }
    }
    .gauge-wrap {
        animation: gauge-shake 0.5s ease-out 1.05s;
    }
    @keyframes gauge-shake {
        0% { transform: translate(0, 0) rotate(0deg); }
        25% { transform: translate(2px, -1px) rotate(0.4deg); }
        50% { transform: translate(-3px, 1px) rotate(-0.5deg); }
        75% { transform: translate(2px, 0) rotate(0.2deg); }
        100% { transform: translate(0, 0) rotate(0deg); }
    }

    @media (prefers-reduced-motion: reduce) {
        .wave-move, .is-live .bubble, .is-driving .dashes, .is-looping .car-wrap,
        .is-driving .car-svg, .is-jittery.is-driving .car-svg, .is-driving .wheel,
        .is-stopped .remaining, .live-dot, .needle-sweep, .needle-tremble, .gauge-wrap {
            animation: none !important;
        }
        .cracks {
            opacity: 0.85;
            animation: none;
        }
        .needle-sweep {
            transform: rotate(131deg);
        }
    }
</style>
