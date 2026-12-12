// A field's label with a quiet icon before it (owner, 10 December 2026: "next to name, maybe there is an icon, next to
// role, maybe there is an icon … grayed out in the same way"). The icon is chosen by the label's words, so every card that
// names a field the same way shows the same mark; a label with no match shows its words alone.
import type { ReactNode } from 'react'
import { Bot, Briefcase, CircleCheck, Cpu, FileText, Folder, FolderKanban, Gauge, Hash, Heading, IdCard, Info, ListTodo, MessageSquareReply, MessagesSquare, Palette, PenLine, ScrollText, ShieldCheck, Tags, UserRound, type LucideIcon } from 'lucide-react'

const ICONS: Record<string, LucideIcon> = {
  name: IdCard, role: Briefcase, 'what it does': Info, 'what it is for': Info, about: Info, instructions: ScrollText,
  'coding agent': Bot, project: FolderKanban, folder: Folder, 'folder it runs in': Folder, model: Cpu, effort: Gauge,
  'the task': ListTodo, 'done when': CircleCheck, 'report back': MessageSquareReply, topic: Hash, 'new value': PenLine,
  conversation: MessagesSquare, 'continue conversation': MessagesSquare, for: UserRound, employee: UserRound,
  'issue text': FileText, permission: ShieldCheck, tags: Tags, title: Heading, look: Palette,
}

export function fieldIcon(label: string): LucideIcon | undefined { return ICONS[label.trim().toLowerCase()] }

export function FieldLabel({ children }: { children: ReactNode }) {
  const Icon = typeof children === 'string' ? fieldIcon(children) : undefined
  return <span className="field-label">{Icon && <Icon size={13} strokeWidth={1.75} aria-hidden="true" />}{children}</span>
}
