export interface SpecialThanksEntry {
  name: string
  reason: string
  description?: string
  url?: string
  avatar?: string
}

export const specialThanks: SpecialThanksEntry[] = [
  {
    name: 'SILENT',
    reason: '前端 UI 框架',
    description: '给 UI 界面带来许多思路以及概念图',
    url: 'https://github.com/SILENT0820',
    avatar: 'https://q.qlogo.cn/g?b=qq&nk=3406389159&s=640'
  },
  {
    name: 'chrono',
    reason: '联机功能',
    description: '辅助启动器实现了远程联机模块',
    avatar: 'https://q.qlogo.cn/g?b=qq&nk=3629236855&s=640'
  },
  {
    name: 'FallenLeaves',
    reason: '合作伙伴',
    description: '给启动器提供了许多思路, 反馈许多 bug',
    url: 'https://github.com/luoye-qingniao',
    avatar: 'https://q.qlogo.cn/g?b=qq&nk=3976261500&s=640'
  },
  {
    name: '耗儿药',
    reason: '内测人员',
    description: '为启动器反馈了许多 bug',
    avatar: 'https://q.qlogo.cn/g?b=qq&nk=2067133761&s=640'
  },
  {
    name: '部鑫',
    reason: '内测人员',
    description: '为启动器反馈了许多 bug',
    avatar: 'https://q.qlogo.cn/g?b=qq&nk=1451173433&s=640'
  },
  {
    name: 'FallenLeaf_Z',
    reason: '宣传者',
    description: '宣传启动器第一人',
    avatar: 'https://q.qlogo.cn/g?b=qq&nk=275831715&s=640'
  }
]
