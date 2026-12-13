<script setup lang="ts">
defineProps<{
  variant: 'account' | 'import' | 'java' | 'layout' | 'appearance'
}>()
</script>

<template>
  <div class="onboarding-art" :class="`art-${variant}`">
    <!-- 账号: 叠放的账号卡片 -->
    <svg v-if="variant === 'account'" viewBox="0 0 400 440" fill="none" aria-hidden="true">
      <ellipse cx="200" cy="384" rx="120" ry="12" fill="var(--bg-tertiary)" opacity="0.7" />
      <g class="float-slow">
        <rect x="86" y="122" width="192" height="252" rx="26" fill="var(--bg-tertiary)" opacity="0.55" />
        <rect x="104" y="100" width="192" height="252" rx="26" fill="var(--bg-tertiary)" opacity="0.8" />
        <rect x="104" y="100" width="192" height="252" rx="26" fill="var(--bg-primary)" />
        <rect x="105" y="101" width="190" height="250" rx="25" fill="none" stroke="var(--primary)" stroke-opacity="0.5" stroke-width="2" />
        <rect x="152" y="136" width="96" height="96" rx="14" fill="var(--bg-tertiary)" />
        <circle cx="200" cy="178" r="22" fill="var(--border)" />
        <rect x="160" y="212" width="80" height="10" rx="5" fill="var(--border)" />
        <rect x="140" y="256" width="120" height="13" rx="6.5" fill="var(--border)" />
        <rect x="160" y="280" width="80" height="10" rx="5" fill="var(--bg-tertiary)" opacity="0.8" />
        <rect x="140" y="308" width="120" height="24" rx="12" fill="var(--primary)" opacity="0.9" />
      </g>
      <g class="pop-in">
        <circle cx="290" cy="126" r="28" fill="var(--primary)" />
        <path
          d="M277 127 l9 9 l17 -19"
          stroke="#ffffff"
          stroke-width="5"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </g>
    </svg>

    <!-- 导入: 文件夹与飞入的方块 -->
    <svg v-else-if="variant === 'import'" viewBox="0 0 400 440" fill="none" aria-hidden="true">
      <ellipse cx="200" cy="384" rx="140" ry="12" fill="var(--bg-tertiary)" opacity="0.7" />
      <g class="float-slow">
        <path
          d="M86 168 h70 l22 26 h136 a20 20 0 0 1 20 20 v120 a20 20 0 0 1 -20 20 h-228 a20 20 0 0 1 -20 -20 v-146 a20 20 0 0 1 20 -20 z"
          fill="var(--bg-tertiary)"
        />
        <path
          d="M86 196 h228 a20 20 0 0 1 20 20 v118 a20 20 0 0 1 -20 20 h-228 a20 20 0 0 1 -20 -20 v-118 a20 20 0 0 1 20 -20 z"
          fill="var(--bg-primary)"
          stroke="var(--border)"
          stroke-width="2"
        />
        <rect x="126" y="238" width="148" height="14" rx="7" fill="var(--border)" />
        <rect x="146" y="266" width="108" height="10" rx="5" fill="var(--bg-tertiary)" />
        <rect x="156" y="300" width="88" height="26" rx="13" fill="var(--primary)" opacity="0.9" />
      </g>
      <g class="import-cube">
        <rect x="286" y="106" width="52" height="52" rx="12" fill="var(--primary)" opacity="0.85" />
        <path d="M300 132 h24 m-12 -12 v24" stroke="#ffffff" stroke-width="4" stroke-linecap="round" />
      </g>
      <g opacity="0.6" class="float-slow">
        <rect x="60" y="112" width="36" height="36" rx="9" fill="var(--bg-tertiary)" />
        <rect x="104" y="86" width="24" height="24" rx="7" fill="var(--border)" />
      </g>
    </svg>

    <!-- Java: 咖啡杯与蒸汽 -->
    <svg v-else-if="variant === 'java'" viewBox="0 0 400 440" fill="none" aria-hidden="true">
      <ellipse cx="200" cy="384" rx="150" ry="12" fill="var(--bg-tertiary)" opacity="0.7" />
      <g opacity="0.85">
        <rect x="40" y="96" width="150" height="46" rx="12" fill="var(--bg-tertiary)" />
        <rect x="56" y="112" width="14" height="14" rx="4" fill="var(--border)" />
        <rect x="80" y="114" width="72" height="10" rx="5" fill="var(--border)" />
        <rect x="40" y="154" width="150" height="46" rx="12" fill="var(--bg-tertiary)" />
        <rect x="56" y="170" width="14" height="14" rx="4" fill="var(--border)" />
        <rect x="80" y="172" width="56" height="10" rx="5" fill="var(--border)" />
        <rect x="40" y="212" width="150" height="46" rx="12" fill="var(--bg-primary)" stroke="var(--primary)" stroke-width="2" />
        <rect x="56" y="228" width="14" height="14" rx="4" fill="var(--primary)" />
        <rect x="80" y="230" width="64" height="10" rx="5" fill="var(--border)" />
        <path d="M164 235 l6 6 l11 -12" stroke="var(--primary)" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" />
      </g>
      <g class="steam" stroke="var(--border)" stroke-width="6" stroke-linecap="round">
        <path class="steam-a" d="M236 214 c-12 -16 12 -28 0 -46" />
        <path class="steam-b" d="M268 206 c-12 -16 12 -28 0 -46" />
        <path class="steam-c" d="M300 214 c-12 -16 12 -28 0 -46" />
      </g>
      <g>
        <path d="M330 268 h12 a28 28 0 0 1 0 56 h-16" stroke="var(--border)" stroke-width="12" stroke-linecap="round" />
        <path
          d="M196 240 h148 v76 a54 54 0 0 1 -54 54 h-40 a54 54 0 0 1 -54 -54 z"
          fill="var(--bg-tertiary)"
          stroke="var(--border)"
          stroke-width="2"
        />
        <ellipse cx="270" cy="240" rx="74" ry="12" fill="var(--primary)" opacity="0.55" />
        <rect x="232" y="292" width="76" height="10" rx="5" fill="var(--border)" />
        <rect x="248" y="312" width="44" height="10" rx="5" fill="var(--border)" opacity="0.6" />
      </g>
      <g class="float-slow">
        <circle cx="96" cy="320" r="30" fill="var(--primary)" />
        <path
          d="M96 304 v28 m-11 -11 l11 11 l11 -11"
          stroke="#ffffff"
          stroke-width="4"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </g>
    </svg>

    <!-- 布局: 三种外壳并排 -->
    <svg v-else-if="variant === 'layout'" viewBox="0 0 400 440" fill="none" aria-hidden="true">
      <ellipse cx="200" cy="378" rx="140" ry="12" fill="var(--bg-tertiary)" opacity="0.7" />
      <!-- 美西螈: 左侧竖向导航 -->
      <g class="float-slow">
        <rect x="48" y="112" width="150" height="200" rx="12" fill="var(--bg-primary)" stroke="var(--primary)" stroke-width="2.5" />
        <rect x="48" y="112" width="150" height="20" rx="12" fill="var(--bg-tertiary)" />
        <circle cx="60" cy="122" r="3.5" fill="var(--primary)" />
        <rect x="48" y="132" width="28" height="180" fill="var(--bg-tertiary)" />
        <rect x="56" y="142" width="12" height="12" rx="3" fill="var(--primary)" />
        <rect x="56" y="162" width="12" height="12" rx="3" fill="var(--border)" />
        <rect x="56" y="182" width="12" height="12" rx="3" fill="var(--border)" />
        <rect x="84" y="142" width="60" height="7" rx="3.5" fill="var(--border)" />
        <rect x="84" y="158" width="100" height="40" rx="7" fill="var(--bg-tertiary)" />
        <rect x="84" y="206" width="60" height="30" rx="7" fill="var(--bg-tertiary)" />
        <rect x="150" y="206" width="34" height="30" rx="7" fill="var(--bg-tertiary)" />
      </g>
      <!-- ZTY: 顶部水平导航 -->
      <g>
        <rect x="196" y="150" width="156" height="136" rx="12" fill="var(--bg-primary)" stroke="var(--border)" stroke-width="2" />
        <rect x="196" y="150" width="156" height="26" rx="12" fill="var(--bg-tertiary)" />
        <rect x="208" y="160" width="34" height="7" rx="3.5" fill="var(--primary)" />
        <rect x="250" y="160" width="16" height="7" rx="3.5" fill="var(--border)" />
        <rect x="272" y="160" width="16" height="7" rx="3.5" fill="var(--border)" />
        <rect x="294" y="160" width="16" height="7" rx="3.5" fill="var(--border)" />
        <rect x="316" y="160" width="24" height="7" rx="3.5" fill="var(--border)" />
        <rect x="206" y="186" width="90" height="8" rx="4" fill="var(--border)" />
        <rect x="206" y="202" width="136" height="38" rx="7" fill="var(--bg-tertiary)" />
        <rect x="206" y="248" width="64" height="28" rx="7" fill="var(--bg-tertiary)" />
        <rect x="278" y="248" width="64" height="28" rx="7" fill="var(--bg-tertiary)" />
      </g>
      <!-- PCL: 左侧小图标 + 右下角按钮 -->
      <g>
        <rect x="72" y="292" width="256" height="76" rx="12" fill="var(--bg-primary)" stroke="var(--border)" stroke-width="2" />
        <rect x="72" y="292" width="30" height="76" fill="var(--bg-tertiary)" />
        <rect x="79" y="300" width="16" height="8" rx="2.5" fill="var(--primary)" />
        <rect x="79" y="312" width="16" height="8" rx="2.5" fill="var(--border)" />
        <rect x="79" y="324" width="16" height="8" rx="2.5" fill="var(--border)" />
        <rect x="110" y="300" width="50" height="6" rx="3" fill="var(--border)" />
        <rect x="110" y="314" width="180" height="26" rx="6" fill="var(--bg-tertiary)" />
        <rect x="264" y="346" width="52" height="14" rx="4" fill="var(--border)" />
        <rect x="264" y="346" width="20" height="14" rx="4" fill="var(--primary)" />
      </g>
      <circle cx="330" cy="104" r="8" fill="var(--primary)" class="float-slow" />
      <circle cx="60" cy="342" r="6" fill="var(--border)" class="float-slow" />
    </svg>

    <!-- 外观: 两张叠放的启动器窗口 -->
    <svg v-else viewBox="0 0 400 440" fill="none" aria-hidden="true">
      <ellipse cx="200" cy="392" rx="140" ry="12" fill="var(--bg-tertiary)" opacity="0.7" />
      <g class="appearance-back" transform="rotate(-7 200 220)">
        <rect x="72" y="128" width="230" height="160" rx="14" fill="var(--bg-primary)" stroke="var(--border)" stroke-width="2" />
        <rect x="72" y="128" width="230" height="26" rx="14" fill="var(--bg-tertiary)" />
        <circle cx="88" cy="141" r="4" fill="var(--border)" />
        <rect x="150" y="176" width="100" height="9" rx="4.5" fill="var(--border)" />
        <rect x="150" y="194" width="70" height="6" rx="3" fill="var(--bg-tertiary)" />
        <rect x="150" y="214" width="130" height="48" rx="9" fill="var(--bg-tertiary)" />
        <rect x="160" y="230" width="32" height="18" rx="5" fill="var(--border)" />
        <rect x="200" y="230" width="32" height="18" rx="5" fill="var(--border)" />
      </g>
      <g class="appearance-front" transform="rotate(5 200 220)">
        <rect x="106" y="176" width="230" height="160" rx="14" fill="var(--bg-primary)" stroke="var(--border)" stroke-width="2" />
        <rect x="106" y="176" width="230" height="26" rx="14" fill="var(--bg-tertiary)" />
        <circle cx="122" cy="189" r="4" fill="var(--primary)" />
        <rect x="184" y="224" width="100" height="9" rx="4.5" fill="var(--border)" />
        <rect x="184" y="242" width="70" height="6" rx="3" fill="var(--bg-tertiary)" />
        <rect x="184" y="262" width="130" height="48" rx="9" fill="var(--bg-tertiary)" />
        <rect x="194" y="278" width="32" height="18" rx="5" fill="var(--border)" />
        <rect x="234" y="278" width="32" height="18" rx="5" fill="var(--primary)" opacity="0.85" />
      </g>
      <g class="float-slow">
        <circle cx="300" cy="118" r="28" fill="var(--bg-tertiary)" />
        <path d="M300 90 a28 28 0 0 1 0 56 z" fill="var(--primary)" />
        <circle cx="300" cy="118" r="28" fill="none" stroke="var(--border)" stroke-width="2" />
      </g>
      <circle cx="86" cy="344" r="8" fill="var(--primary)" class="float-slow" />
      <circle cx="332" cy="352" r="6" fill="var(--border)" class="float-slow" />
    </svg>
  </div>
</template>

<style scoped>
.onboarding-art {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  padding: 2rem;
}

.onboarding-art svg {
  width: 100%;
  max-width: 24rem;
  max-height: 100%;
}

.float-slow {
  animation: art-float 6s ease-in-out infinite;
}

.appearance-back {
  transform-box: fill-box;
  transform-origin: center;
  animation: art-tilt-back 7s ease-in-out infinite;
}

.appearance-front {
  transform-box: fill-box;
  transform-origin: center;
  animation: art-tilt-front 7s ease-in-out infinite;
}

.steam path {
  animation: art-rise 3s ease-in-out infinite;
}

.steam .steam-b {
  animation-delay: -1s;
}

.steam .steam-c {
  animation-delay: -2s;
}

.pop-in {
  transform-box: fill-box;
  transform-origin: center;
  animation: art-pop 700ms 300ms cubic-bezier(0.34, 1.56, 0.64, 1) both;
}

.import-cube {
  transform-box: fill-box;
  transform-origin: center;
  animation: art-bob 3.2s ease-in-out infinite;
}

@keyframes art-float {
  0%,
  100% {
    transform: translateY(0);
  }
  50% {
    transform: translateY(-6px);
  }
}

@keyframes art-tilt-back {
  0%,
  100% {
    transform: rotate(-7deg) translateY(0);
  }
  50% {
    transform: rotate(-6deg) translateY(-6px);
  }
}

@keyframes art-tilt-front {
  0%,
  100% {
    transform: rotate(5deg) translateY(0);
  }
  50% {
    transform: rotate(4deg) translateY(-8px);
  }
}

@keyframes art-rise {
  0% {
    opacity: 0;
    transform: translateY(10px);
  }
  40% {
    opacity: 0.9;
  }
  100% {
    opacity: 0;
    transform: translateY(-14px);
  }
}

@keyframes art-pop {
  from {
    opacity: 0;
    transform: scale(0.4);
  }
}

@keyframes art-bob {
  0%,
  100% {
    transform: translateY(0);
  }
  50% {
    transform: translateY(-8px);
  }
}

@media (prefers-reduced-motion: reduce) {
  .float-slow,
  .appearance-back,
  .appearance-front,
  .steam path,
  .pop-in,
  .import-cube {
    animation: none;
  }
}
</style>
