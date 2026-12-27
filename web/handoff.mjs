export class Handoff {
  constructor(id, frames) {
    this.frames = frames
    this.choice = { seq: 0, id }
    this.visible = frames.get(id)
    this.mode = 'loading'
  }

  choose(id) {
    if (!this.frames.has(id) || id === this.choice.id) return
    this.choice = { seq: this.choice.seq + 1, id }
    if (this.mode === 'live') {
      return { type: 'Select', attempt: this.pending.attempt, ...this.choice }
    }
  }

  begin(attempt) {
    this.pending = { attempt }
    this.mode = 'loading'
  }

  prepare(attempt, view) {
    const { releaseId, frameKey } = this.visible
    this.mode = 'priming'
    this.pending = { attempt, releaseId, frameKey, view }
    return { type: 'Prepare', v: 1, ...this.pending }
  }

  firstFrame(message, currentView) {
    if (this.mode !== 'priming' || message.type !== 'FirstFrame') return
    const { attempt, releaseId, frameKey, view } = this.pending
    if (message.attempt !== attempt || message.releaseId !== releaseId ||
        message.frameKey !== frameKey || message.view !== view || currentView !== view ||
        this.visible.frameKey !== frameKey || this.visible.releaseId !== releaseId) return
    this.mode = 'live'
    return { type: 'TakeOver', attempt, frameKey, view, ...this.choice }
  }

  fail({ type, attempt }) {
    if (type !== 'Failed' || !this.pending || this.pending.attempt !== attempt) return false
    this.pending = undefined
    this.mode = 'static'
    return true
  }

  decoded({ seq, id }) {
    if (this.mode !== 'static' || this.choice.seq !== seq || this.choice.id !== id) return false
    this.visible = this.frames.get(id)
    return true
  }
}
