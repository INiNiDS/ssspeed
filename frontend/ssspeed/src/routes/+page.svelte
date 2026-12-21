<script lang="ts">
    type Step = 'idle' | 'measuring' | 'finished';
    let step = $state<Step>('idle');
    function start() {
        step = 'measuring';
    }
</script>

<div class="min-h-screen flex flex-col bg-[#171a21] text-white">

    <header class="flex justify-center items-center p-4">
        <h1 class="text-base font-bold">Ssspeed</h1>
    </header>

    <main class="flex-1 flex items-center justify-center gap-4">
        <div class="flex flex-col items-center">
            Current step is {step}
            {#if step == 'idle'}
                <hc-button class="p-3" onclick={start}>Start</hc-button>
            {/if}
        </div>
    </main>

    <footer class="flex justify-center items-center bg-[#0f1012] p-3 text-sm">
        Ssspeed. All rights reserved.
    </footer>
</div>