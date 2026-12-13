<script setup lang="ts">
const emit = defineEmits<{
  (e: 'finish'): void
}>()

const sparks = [
  { left: '18%', top: '24%', size: 10, delay: 0, shape: 'round' },
  { left: '28%', top: '70%', size: 14, delay: 0.6, shape: 'square' },
  { left: '76%', top: '22%', size: 12, delay: 0.3, shape: 'square' },
  { left: '82%', top: '64%', size: 9, delay: 0.9, shape: 'round' },
  { left: '64%', top: '82%', size: 7, delay: 1.2, shape: 'round' },
  { left: '38%', top: '14%', size: 6, delay: 1.5, shape: 'round' }
] as const
</script>

<template>
  <div class="welcome-step" @click="emit('finish')">
    <span
      v-for="(spark, index) in sparks"
      :key="index"
      class="welcome-spark"
      :class="spark.shape === 'round' ? 'round' : 'square'"
      :style="{
        left: spark.left,
        top: spark.top,
        width: `${spark.size}px`,
        height: `${spark.size}px`,
        animationDelay: `${spark.delay}s`
      }"
      aria-hidden="true"
    />
    <div class="welcome-logo">
      <span class="welcome-ring" aria-hidden="true"></span>
      <img src="/icon.ico" alt="Zest To You" />
    </div>
    <div class="welcome-copy">
      <h1>Zest To You</h1>
      <p>全部设置完成，点击任意位置即可进入启动器。</p>
    </div>
    <button type="button" class="welcome-action" @click.stop="emit('finish')">
      开始使用
      <i class="pi pi-arrow-right"></i>
    </button>
  </div>
</template>

<style scoped>
.welcome-step {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2rem;
  width: 100%;
  height: 100%;
  text-align: center;
  cursor: pointer;
}

.welcome-logo {
  position: relative;
  width: 10rem;
  height: 10rem;
  animation: welcome-logo 900ms cubic-bezier(0.16, 1, 0.3, 1) both;
}

.welcome-logo img {
  position: relative;
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.welcome-ring {
  position: absolute;
  inset: -24%;
  border-radius: 50%;
  background: radial-gradient(circle, var(--accent-soft) 0%, transparent 68%);
  animation: welcome-breathe 4s ease-in-out infinite;
}

.welcome-copy {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
  animation: welcome-rise 700ms 250ms cubic-bezier(0.16, 1, 0.3, 1) both;
}

.welcome-copy h1 {
  margin: 0;
  font-size: 3rem;
  font-weight: 800;
  line-height: 1;
  color: var(--text-primary);
}

.welcome-copy p {
  margin: 0;
  font-size: 1rem;
  color: var(--text-secondary);
}

.welcome-action {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.7rem 1.4rem;
  border: none;
  border-radius: 999px;
  background: var(--primary);
  color: #fff;
  font-size: 1rem;
  font-weight: 600;
  cursor: pointer;
  animation: welcome-rise 700ms 450ms cubic-bezier(0.16, 1, 0.3, 1) both;
  transition: background-color 0.15s ease, transform 0.15s ease;
}

.welcome-action:hover {
  background: var(--primary-dark);
}

.welcome-action:active {
  transform: scale(0.98);
}

.welcome-spark {
  position: absolute;
  border-radius: 3px;
  background: var(--primary);
  opacity: 0;
  pointer-events: none;
  animation: welcome-spark 5s ease-in-out infinite;
}

.welcome-spark.round {
  border-radius: 50%;
}

@keyframes welcome-logo {
  from {
    opacity: 0;
    transform: scale(0.6) rotate(-8deg);
  }
}

@keyframes welcome-rise {
  from {
    opacity: 0;
    transform: translateY(18px);
  }
}

@keyframes welcome-breathe {
  0%,
  100% {
    transform: scale(0.92);
    opacity: 0.7;
  }
  50% {
    transform: scale(1.06);
    opacity: 1;
  }
}

@keyframes welcome-spark {
  0% {
    opacity: 0;
    transform: translateY(12px) rotate(0deg) scale(0.6);
  }
  30%,
  70% {
    opacity: 0.55;
  }
  100% {
    opacity: 0;
    transform: translateY(-28px) rotate(90deg) scale(1);
  }
}

@media (prefers-reduced-motion: reduce) {
  .welcome-logo,
  .welcome-ring,
  .welcome-copy,
  .welcome-action {
    animation: none;
  }

  .welcome-spark {
    display: none;
  }
}
</style>
