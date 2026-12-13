<template>
  <div class="not-found">
    <div class="not-found-content">
      <h1 class="not-found-code">404</h1>
      <p class="not-found-text">页面不存在</p>
      <button class="not-found-btn" @click="goHome">
        <i class="pi pi-home"></i>
        <span>返回首页</span>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { useRouter } from 'vue-router'

const router = useRouter()

function goHome() {
  router.push('/')
}
</script>

<style scoped>
.not-found {
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-secondary);
}

.not-found-content {
  text-align: center;
}

.not-found-code {
  font-size: 72px;
  font-weight: 600;
  margin: 0;
  color: var(--text-muted);
  font-family: var(--font-mono);
  line-height: 1;
}

.not-found-text {
  font-size: 14px;
  color: var(--text-secondary);
  margin: 12px 0 24px;
}

.not-found-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 16px;
  background: var(--primary-dark);
  border: none;
  border-radius: var(--ctl-radius);
  color: #fff;
  font-family: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease;
}

.not-found-btn:hover {
  background: #1d4ed8;
}
</style>
