<template>
  <div class="ack-panel fade-in">
    <!-- 开发者 -->
    <div class="ack-section">
      <h3 class="section-title"><i class="pi pi-users"></i> 开发者</h3>
      <div v-if="developers.length > 0" class="card-grid">
        <div v-for="(dev, i) in developers" :key="i" class="person-card">
          <div class="person-avatar">
            <img v-if="dev.avatar" :src="dev.avatar" :alt="dev.name" class="avatar-img" />
            <span v-else>{{ getInitials(dev.name) }}</span>
          </div>
          <div class="person-info">
            <div class="person-header">
              <h4 class="person-name">{{ dev.name }}</h4>
              <span class="person-role">{{ dev.role }}</span>
            </div>
            <p v-if="dev.description" class="person-desc">{{ dev.description }}</p>
            <div v-if="dev.links && dev.links.length > 0" class="person-links">
              <a
                v-for="(link, j) in dev.links"
                :key="j"
                :href="link.url"
                target="_blank"
                rel="noopener noreferrer"
                class="person-link"
              >
                <i class="pi pi-external-link"></i>
                <span>{{ link.label }}</span>
              </a>
            </div>
          </div>
        </div>
      </div>
      <div v-else class="empty-state">
        <i class="pi pi-info-circle"></i>
        <span>暂无开发者信息</span>
      </div>
    </div>

    <!-- 特别鸣谢 -->
    <div class="ack-section">
      <h3 class="section-title"><i class="pi pi-heart"></i> 特别鸣谢</h3>
      <div v-if="specialThanks.length > 0" class="card-grid">
        <div v-for="(entry, i) in specialThanks" :key="i" class="person-card">
          <div class="person-avatar thanks-avatar">
            <img v-if="entry.avatar" :src="entry.avatar" :alt="entry.name" class="avatar-img" />
            <i v-else class="pi pi-star"></i>
          </div>
          <div class="person-info">
            <div class="person-header">
              <h4 class="person-name">{{ entry.name }}</h4>
              <span class="person-role">{{ entry.reason }}</span>
            </div>
            <p v-if="entry.description" class="person-desc">{{ entry.description }}</p>
            <div v-if="entry.url" class="person-links">
              <a :href="entry.url" target="_blank" rel="noopener noreferrer" class="person-link">
                <i class="pi pi-external-link"></i>
                <span>访问</span>
              </a>
            </div>
          </div>
        </div>
      </div>
      <div v-else class="empty-state">
        <i class="pi pi-info-circle"></i>
        <span>暂无特别鸣谢</span>
      </div>
    </div>

    <!-- 赞助者 -->
    <div class="ack-section">
      <h3 class="section-title"><i class="pi pi-dollar"></i> 赞助者</h3>
      <div v-if="sponsors.length > 0" class="table-wrapper">
        <table class="sponsor-table">
          <thead>
            <tr>
              <th>赞助者姓名</th>
              <th>赞助时间</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(sponsor, i) in sponsors" :key="i">
              <td class="sponsor-name">{{ sponsor.name }}</td>
              <td class="sponsor-date">{{ formatDate(sponsor.date) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-else class="empty-state">
        <i class="pi pi-info-circle"></i>
        <span>暂无赞助者</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { developers } from '@/data/about/developers'
import { specialThanks } from '@/data/about/specialThanks'
import { sponsors } from '@/data/about/sponsors'

function getInitials(name: string): string {
  const parts = name.trim().split(/\s+/)
  if (parts.length === 1) {
    return parts[0].slice(0, 2).toUpperCase()
  }
  return (parts[0][0] + parts[1][0]).toUpperCase()
}

function formatDate(date: string): string {
  if (!date) return ''
  try {
    const d = new Date(date)
    if (Number.isNaN(d.getTime())) return date
    return d.toLocaleDateString('zh-CN', { year: 'numeric', month: '2-digit', day: '2-digit' })
  } catch {
    return date
  }
}
</script>

<style scoped>
.ack-panel {
  display: grid;
  gap: 16px;
}

.ack-section {
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: var(--card-radius);
  padding: 20px;
}

.section-title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
  margin: 0 0 16px;
}

.section-title i {
  font-size: 16px;
  color: var(--text-secondary);
}

/* 卡片网格 */
.card-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
  gap: 12px;
}

.person-card {
  display: flex;
  gap: 16px;
  padding: 16px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
  transition: border-color 0.15s ease;
}

.person-card:hover {
  border-color: color-mix(in srgb, var(--text-muted) 45%, transparent);
}

/* 头像保留圆形, 只用中性底 */
.person-avatar {
  width: 48px;
  height: 48px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 15px;
  font-weight: 500;
  overflow: hidden;
}

.avatar-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  border-radius: 50%;
}

.thanks-avatar {
  background: var(--bg-tertiary);
  color: var(--text-secondary);
}

.thanks-avatar i {
  font-size: 16px;
  color: inherit;
}

.person-info {
  flex: 1;
  min-width: 0;
}

.person-header {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 4px;
}

.person-name {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-primary);
  margin: 0;
}

/* 角色标签: 小圆角, 中性底 */
.person-role {
  font-size: 11px;
  color: var(--text-secondary);
  background: var(--bg-tertiary);
  padding: 1px 6px;
  border-radius: 4px;
}

.person-desc {
  font-size: 12px;
  color: var(--text-secondary);
  margin: 0 0 8px;
  line-height: 1.7;
}

.person-links {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.person-link {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--bg-tertiary);
  color: var(--text-secondary);
  font-size: 11px;
  text-decoration: none;
  transition: background-color 0.15s ease, color 0.15s ease;
}

.person-link i {
  font-size: 11px;
  color: inherit;
}

.person-link:hover {
  background: var(--bg-secondary);
  color: var(--text-primary);
}

/* 赞助者表格 */
.table-wrapper {
  overflow-x: auto;
  border: 1px solid var(--border);
  border-radius: var(--ctl-radius);
}

.sponsor-table {
  width: 100%;
  border-collapse: collapse;
  background: var(--bg-primary);
}

.sponsor-table thead th {
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 500;
  text-align: left;
  padding: 10px 16px;
  border-bottom: 1px solid var(--border);
}

.sponsor-table tbody td {
  padding: 10px 16px;
  font-size: 13px;
  color: var(--text-primary);
  border-bottom: 1px solid var(--border);
}

.sponsor-table tbody tr:last-child td {
  border-bottom: none;
}

.sponsor-table tbody tr:hover {
  background: var(--bg-secondary);
}

.sponsor-name {
  font-weight: 500;
}

.sponsor-date {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-muted);
}

/* 空状态 */
.empty-state {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 32px 16px;
  background: var(--bg-secondary);
  border: 1px dashed var(--border);
  border-radius: var(--ctl-radius);
  color: var(--text-muted);
  font-size: 12px;
}

.empty-state i {
  font-size: 16px;
  color: inherit;
}
</style>
