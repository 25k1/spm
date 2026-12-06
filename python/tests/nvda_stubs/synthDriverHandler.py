class _Notification:
	def __init__(self):
		self.calls = []

	def notify(self, **values):
		self.calls.append(values)


synthIndexReached = _Notification()
synthDoneSpeaking = _Notification()


class VoiceInfo:
	def __init__(self, id, name, language):
		self.id, self.name, self.language = id, name, language


class SynthDriver:
	@classmethod
	def VoiceSetting(cls):
		return "voice"

	@classmethod
	def RateSetting(cls):
		return "rate"

	@classmethod
	def RateBoostSetting(cls):
		return "rateBoost"

	@classmethod
	def PitchSetting(cls):
		return "pitch"

	@classmethod
	def InflectionSetting(cls):
		return "inflection"

	@classmethod
	def VolumeSetting(cls):
		return "volume"

	def __init__(self):
		pass
