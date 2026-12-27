import { describe, expect, it } from 'vitest'
import { groupTurn } from './GroupTurnCard'

const prompt = 'Group "Testing". These are the recent messages you have not seen:\n[15:13] Ada: I am well.\n[15:14] Owner (answer this): What model are you?\nAnd who is here?\nYour final reply is posted to the group thread; reply exactly (pass).'

describe('groupTurn', () => {
  it('reads the card fields the daemon sends', () => {
    expect(groupTurn({ groupName: 'Testing', authorName: 'Owner', triggerText: 'Hello' }, prompt)).toEqual({ group: 'Testing', author: 'Owner', text: 'Hello' })
  })
  it('counts what else the same turn answers', () => {
    expect(groupTurn({ triggerCount: 3 }, prompt).earlier).toBe(2)
    expect(groupTurn({ triggerCount: 1 }, prompt).earlier).toBeUndefined()
  })
  it('reads the question out of a turn stored before those fields existed', () => {
    expect(groupTurn({}, prompt)).toEqual({ group: 'Testing', author: 'Owner', text: 'What model are you?\nAnd who is here?' })
  })
})
