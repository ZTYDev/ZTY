export interface Developer {
  name: string
  role: string
  description?: string
  avatar?: string
  links?: {
    label: string
    url: string
  }[]
}

export const developers: Developer[] = [
  {
    name: 'ZYS',
    role: '全栈开发',
    description: '启动器核心开发与维护',
    avatar: 'https://q.qlogo.cn/g?b=qq&nk=3554534949&s=640',
    links: [
      { label: 'GitHub', url: 'https://github.com/ZTYDev' }
    ]
  }
]
