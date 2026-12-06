class _Command:
	def __init__(self, **values):
		self.__dict__.update(values)


class BreakCommand(_Command):
	pass


class CharacterModeCommand(_Command):
	pass


class IndexCommand(_Command):
	pass


class LangChangeCommand(_Command):
	pass


class PitchCommand(_Command):
	pass


class RateCommand(_Command):
	pass


class VolumeCommand(_Command):
	pass
