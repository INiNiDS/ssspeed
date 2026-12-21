<script lang="ts">
    import SpeedTest from "@cloudflare/speedtest";

    type Step = 'idle' | 'measuring' | 'finished';
    let step = $state<Step>('idle');
    let status = $state('');
    let error = $state<string | null>(null);

    let download = $state<number | null>(null);
    let upload = $state<number | null>(null);
    let ping = $state<number | null>(null);
    let jitter = $state<number | null>(null);

    function start() {
        step = 'measuring';
        error = null;
        status = 'Starting...';

        download = null;
        jitter = null;
        ping = null;
        upload = null;

        const engine = new SpeedTest({
            autoStart: true,
            measurementTargets: ['http://localhost:7645'],
            measurementDownloadPath: '/download',
            measurementUploadPath: '/upload',
            measurements: [
                {type: 'latency', numPackets: 10},
                {type: 'download', bytes: 1_000_000, count: 5},
                {type: 'download', bytes: 10_000_000, count: 5},
                {type: 'upload', bytes: 1_000_000, count: 5},
                {type: 'upload', bytes: 5_000_000, count: 5},
            ]
        });
        engine.onResultsChange = ({type}) => {
            status = `Checking ${type}`;
            const s = engine.results.getSummary();
            if (s.latency != null) ping = s.latency;
            if (s.download != null) download = s.download / 1_000_000 // bps -> Mbps;
            if (s.upload != null) upload = s.upload / 1_000_000 // bps -> Mbps;
            if (s.jitter != null) jitter = s.jitter;
        };

        engine.onFinish = (result) => {
            const s = result.getSummary();
            ping = s.latency ?? ping;
            jitter = s.jitter ?? jitter;
            download = s.download != null ? s.download / 1_000_000 : download;
            upload = s.upload != null ? s.upload / 1_000_000 : upload;
            status = 'Ready';
            step = 'finished';
        }

        engine.onError = (err) => {
            error = String(err);
            step = 'idle'
        }
    }

</script>

<div class="min-h-screen flex flex-col bg-[#171a21] text-white">

    <header class="flex justify-center items-center p-4">
        <h1 class="text-base font-bold">Ssspeed</h1>
    </header>

    <main class="flex-1 flex items-center justify-center gap-4">
        <div class="flex flex-col items-center">
            {status}

            {#if error != null}
                {error}
            {/if}
            {#if step == 'idle'}
                <hc-button class="p-3" onclick={start}>Start</hc-button>
            {:else if step == 'measuring'}
                <div class="flex flex-col items-center justify-center gap-4">
                    Download is {download}
                    Upload is {upload}
                    Jitter is {jitter}
                    Ping is {ping}
                </div>
            {:else}
                <div class="flex flex-col items-center justify-center gap-4">
                    Download is {download}
                    Upload is {upload}
                    Jitter is {jitter}
                    Ping is {ping}
                </div>
                <hc-button class="p-3" onclick={start}>Rerun</hc-button>
            {/if}
        </div>
    </main>

    <footer class="flex justify-center items-center bg-[#0f1012] p-3 text-sm">
        Ssspeed. All rights reserved.
    </footer>
</div>