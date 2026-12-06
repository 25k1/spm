class BooleanDriverSetting:
	def __init__(self, id, label, **options):
		self.id, self.label, self.options = id, label, options


class NumericDriverSetting(BooleanDriverSetting):
	pass
