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
    <hc-section tone="grid">
        <div class="flex flex-col min-h-screen justify-between">
            <header class="flex justify-center items-center py-10 text-5xl">
                <h1 class="text-base font-bold">Ssspeed</h1>
            </header>

            <main class="flex-1 flex items-center justify-center gap-4 -mt-8">
                <div class="flex flex-col items-center">
                    <h2 class="text-xl">{status}</h2>

                    {#if error != null}
                        {error}
                    {/if}
                    {#if step == 'idle'}
                        Press the button to start
                        <hc-button class="p-3" onclick={start}>Start</hc-button>
                    {:else if step == 'measuring'}

                    {:else}
                        <div class="grid grid-cols-2 gap-3 w-full max-w-sm my-6 px-2">
                            <hc-section tone="wash" compact class="p-2 rounded-xl border-2 border-gray-500 flex">

                                <hc-kicker>Download</hc-kicker>
                                <hc-heading class="font-tektur">
                                    <div class="text-white font-tektur font-bold justify-center flex">
                                        <span>{download.toFixed(2)}</span>
                                        <span class="text-sm">Mbit/s</span>
                                    </div>
                                </hc-heading>
                            </hc-section>
                            <hc-section tone="wash" compact class="p-2 rounded-xl border-2 border-gray-500 flex">

                                <hc-kicker>Upload is</hc-kicker>
                                <hc-heading class="font-tektur">
                                    <div class="text-white font-tektur font-bold justify-center flex">
                                        <span>{upload.toFixed(2)}</span>
                                        <span class="text-sm">Mbit/s</span>
                                    </div>
                                </hc-heading>
                            </hc-section>
                            <hc-section tone="wash" compact class="p-2 rounded-xl border-2 border-gray-500 flex">

                                <hc-kicker>Ping is</hc-kicker>
                                <hc-heading class="font-tektur">
                                    <div class="text-white font-tektur font-bold justify-center flex">
                                        <span>{ping.toFixed(2)}</span>
                                        <span class="text-sm">Mbit/s</span>
                                    </div>
                                </hc-heading>
                            </hc-section>
                            <hc-section tone="wash" compact class="p-2 rounded-xl border-2 border-gray-500 flex">

                                <hc-kicker>Jitter is</hc-kicker>
                                <hc-heading class="font-tektur">
                                    <div class="text-white font-tektur font-bold justify-center flex">
                                        <span>{jitter.toFixed(2)}</span>
                                        <span class="text-sm">Mbit/s</span>
                                    </div>
                                </hc-heading>
                            </hc-section>
                        </div>

                        <hc-button class="p-3" onclick={start}>Rerun</hc-button>
                    {/if}
                </div>
            </main>
            <footer class="flex justify-center items-center bg-[#0f1012] p-5 text-sm rounded-xl mb-3">
                Ssspeed. All rights reserved.
            </footer>
        </div>
    </hc-section>
</div>