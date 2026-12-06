import logging
import os
import queue
import threading
from collections import OrderedDict

import config
import nvwave
from autoSettingsUtils.driverSetting import BooleanDriverSetting, NumericDriverSetting
from logHandler import log
from speech.commands import (
	BreakCommand,
	CharacterModeCommand,
	IndexCommand,
	LangChangeCommand,
	PitchCommand,
	RateCommand,
	VolumeCommand,
)
from synthDriverHandler import SynthDriver as BaseSynthDriver, VoiceInfo, synthDoneSpeaking, synthIndexReached

from . import _capi

_HERE = os.path.dirname(os.path.abspath(__file__))
RESOURCES = os.path.join(_HERE, "speakingmouse.spmres")
LONGEST_BREAK = 60000
BOOSTED_TEMPO_SPAN = 200
PAUSES_SCALE = 2
EDGE_SILENCE = 20

_LOG_WRITERS = {
	_capi.LogLevel.DEBUG: log.debug,
	_capi.LogLevel.INFO: log.info,
	_capi.LogLevel.WARNING: log.warning,
	_capi.LogLevel.ERROR: log.error,
}


def outputDevice():
	try:
		return config.conf["audio"]["outputDevice"]
	except KeyError:
		return config.conf["speech"]["outputDevice"]


def percentToDigit(percent):
	return max(0, min(9, int(percent * 9 / 100.0 + 0.5)))


def digitToPercent(digit):
	return int(digit * 100 / 9.0 + 0.5) if digit is not None else 50


def clampPercent(value):
	return max(0, min(100, int(value)))


def rateSettings(rate, boost):
	rate = clampPercent(rate)
	return {"rate": rate, "tempo": 100 + rate * BOOSTED_TEMPO_SPAN // 100 if boost else 100}


def forwardLog(level, message):
	_LOG_WRITERS.get(level, log.info)("Speaking Mouse: %s" % message)


class _Worker(threading.Thread):
	def __init__(self):
		super().__init__(name="speakingMouse", daemon=True)
		self.tasks = queue.Queue()

	def run(self):
		while True:
			task = self.tasks.get()
			if task is None:
				return
			try:
				task()
			except Exception:
				log.error("Speaking Mouse: speech task failed", exc_info=True)

	def drop(self):
		try:
			while True:
				self.tasks.get_nowait()
		except queue.Empty:
			pass


class SynthDriver(BaseSynthDriver):
	name = "speakingMouse"
	description = "Говорящая мышь 5.0 (Speaking Mouse)"

	supportedSettings = (
		BaseSynthDriver.VoiceSetting(),
		BaseSynthDriver.RateSetting(),
		BaseSynthDriver.RateBoostSetting(),
		BaseSynthDriver.PitchSetting(),
		BaseSynthDriver.InflectionSetting(),
		BaseSynthDriver.VolumeSetting(),
		NumericDriverSetting("timbre", "&Тембр", defaultVal=50, minStep=11),
		NumericDriverSetting("pauses", "&Паузы между фразами", defaultVal=50, minStep=5),
		BooleanDriverSetting("stress", "&Ударения по словарю", defaultVal=True),
	)
	supportedCommands = {
		IndexCommand,
		CharacterModeCommand,
		LangChangeCommand,
		BreakCommand,
		PitchCommand,
		RateCommand,
		VolumeCommand,
	}
	supportedNotifications = {synthIndexReached, synthDoneSpeaking}

	@classmethod
	def check(cls):
		return os.path.isfile(RESOURCES)

	def __init__(self):
		super().__init__()
		self._engine = _capi.Engine(RESOURCES)
		self._engine.library.set_log(forwardLog, _capi.LogLevel.DEBUG if log.isEnabledFor(logging.DEBUG) else _capi.LogLevel.INFO)
		self._voices = _capi.voices(self._engine.library)
		self._voice = 2
		self._rate = 50
		self._rateBoost = False
		self._pitch = 50
		self._volume = 100
		self._pauses = 50
		self._stress = True
		self._timbre, self._inflection = self._presetLevels(self._voice)
		self._generation = 0
		self._player = None
		self._worker = _Worker()
		self._worker.start()

	def terminate(self):
		self.cancel()
		self._worker.tasks.put(None)
		self._worker.join()
		if self._player:
			self._player.close()
			self._player = None
		self._engine.close()
		self._engine.library.set_log(None)

	def speak(self, speechSequence):
		generation = self._generation
		utterance = self._engine.utterance()
		charMode = False
		for item in speechSequence:
			if isinstance(item, str):
				character = item.strip()
				if charMode and len(character) == 1:
					utterance.spell(character)
				elif item.strip():
					utterance.text(item)
			elif isinstance(item, IndexCommand):
				utterance.mark(str(item.index))
			elif isinstance(item, CharacterModeCommand):
				charMode = item.state
			elif isinstance(item, BreakCommand):
				utterance.pause(max(0, min(LONGEST_BREAK, int(item.time))))
			elif isinstance(item, PitchCommand):
				utterance.set("tune", clampPercent(item.newValue))
			elif isinstance(item, RateCommand):
				for name, value in rateSettings(item.newValue, self._rateBoost).items():
					utterance.set(name, value)
			elif isinstance(item, VolumeCommand):
				utterance.set("volume", clampPercent(item.newValue))
		settings = self._settings()
		self._worker.tasks.put(lambda: self._speakTask(generation, utterance, settings))

	def cancel(self):
		self._generation += 1
		self._worker.drop()
		self._engine.stop()
		if self._player:
			self._player.stop()

	def pause(self, switch):
		if self._player:
			self._player.pause(switch)

	def _settings(self):
		return self._engine.settings(
			voice=self._voice,
			tune=clampPercent(self._pitch),
			volume=clampPercent(self._volume),
			timbre=percentToDigit(self._timbre),
			melody=percentToDigit(self._inflection),
			pauses=clampPercent(self._pauses) * PAUSES_SCALE,
			stress=self._stress,
			fresh=True,
			trim_silence=EDGE_SILENCE,
			**rateSettings(self._rate, self._rateBoost),
		)

	def _isCancelled(self, generation):
		return generation != self._generation

	def _speakTask(self, generation, utterance, settings):
		if self._isCancelled(generation):
			return
		self._preparePlayer()

		def reached(index):
			if not self._isCancelled(generation):
				synthIndexReached.notify(synth=self, index=index)

		def onMark(name, sample):
			if not self._isCancelled(generation):
				self._player.feed(b"", onDone=lambda index=int(name): reached(index))

		self._engine.speak(utterance, settings, lambda data: self._feed(generation, data), onMark)
		if self._isCancelled(generation):
			return
		self._player.idle()
		if not self._isCancelled(generation):
			synthDoneSpeaking.notify(synth=self)

	def _preparePlayer(self):
		if self._player:
			return
		self._player = nvwave.WavePlayer(
			channels=1,
			samplesPerSec=_capi.SAMPLE_RATE,
			bitsPerSample=16,
			outputDevice=outputDevice(),
		)

	def _feed(self, generation, data):
		if self._isCancelled(generation):
			return False
		if data:
			self._player.feed(data)
		return not self._isCancelled(generation)

	def _presetLevels(self, voice):
		preset = self._engine.preset(voice)
		return digitToPercent(preset.timbre), digitToPercent(preset.melody)

	def _get_availableVoices(self):
		return OrderedDict(
			(voice.id, VoiceInfo(voice.id, voice.name, "ru")) for voice in self._voices
		)

	def _get_voice(self):
		return self._voices[self._voice].id

	def _set_voice(self, voice):
		for i, info in enumerate(self._voices):
			if info.id == voice:
				if i != self._voice:
					self._voice = i
					self._timbre, self._inflection = self._presetLevels(i)
				return

	def _get_rate(self):
		return self._rate

	def _set_rate(self, value):
		self._rate = value

	def _get_rateBoost(self):
		return self._rateBoost

	def _set_rateBoost(self, value):
		self._rateBoost = bool(value)

	def _get_pitch(self):
		return self._pitch

	def _set_pitch(self, value):
		self._pitch = value

	def _get_inflection(self):
		return self._inflection

	def _set_inflection(self, value):
		self._inflection = value

	def _get_volume(self):
		return self._volume

	def _set_volume(self, value):
		self._volume = value

	def _get_timbre(self):
		return self._timbre

	def _set_timbre(self, value):
		self._timbre = value

	def _get_pauses(self):
		return self._pauses

	def _set_pauses(self, value):
		self._pauses = value

	def _get_stress(self):
		return self._stress

	def _set_stress(self, value):
		self._stress = bool(value)
