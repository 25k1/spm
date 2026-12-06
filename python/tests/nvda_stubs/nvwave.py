events = []


class WavePlayer:
	def __init__(self, **options):
		self.options = options

	def feed(self, data, onDone=None):
		if data:
			events.append(("audio", len(data)))
		if onDone:
			onDone()

	def idle(self):
		events.append(("idle", 0))

	def stop(self):
		events.append(("stop", 0))

	def pause(self, switch):
		pass

	def close(self):
		pass
