import ctypes
import logging
import os
import shutil
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
LIBRARY = os.environ.get("SPM_LIBRARY", "")
PACK = os.environ.get("SPM_TEST_PACK", "")


def setUpModule():
	global driver, commands, nvwave, handler, folder
	if not os.path.isfile(LIBRARY) or not os.path.isfile(PACK):
		raise unittest.SkipTest("no library or resource pack")
	folder = tempfile.mkdtemp(prefix="spm-driver-")
	package = os.path.join(folder, "speakingMouse")
	shutil.copytree(os.path.join(ROOT, "addon", "synthDrivers", "speakingMouse"), package, ignore=shutil.ignore_patterns("__pycache__"))
	shutil.copy(os.path.join(ROOT, "python", "spm_ctypes", "binding.py"), os.path.join(package, "_capi.py"))
	architecture = os.path.join(package, "x64" if ctypes.sizeof(ctypes.c_void_p) == 8 else "x86")
	os.makedirs(architecture)
	shutil.copy(LIBRARY, os.path.join(architecture, os.path.basename(LIBRARY)))
	shutil.copy(PACK, os.path.join(package, "speakingmouse.spmres"))
	sys.path[:0] = [os.path.join(HERE, "nvda_stubs"), folder]
	import nvwave as stub_player
	import speech.commands as stub_commands
	import speakingMouse

	logging.getLogger("nvda").setLevel(logging.DEBUG)
	handler = Collector()
	logging.getLogger("nvda").addHandler(handler)
	driver, commands, nvwave = speakingMouse, stub_commands, stub_player


def tearDownModule():
	shutil.rmtree(folder, ignore_errors=True)


class Collector(logging.Handler):
	def __init__(self):
		super().__init__()
		self.messages = []

	def emit(self, record):
		self.messages.append((record.levelno, record.getMessage()))


class DriverTest(unittest.TestCase):
	def setUp(self):
		import synthDriverHandler

		self.handler = synthDriverHandler
		self.synth = driver.SynthDriver()
		nvwave.events.clear()
		self.handler.synthIndexReached.calls.clear()
		self.handler.synthDoneSpeaking.calls.clear()

	def tearDown(self):
		self.synth.terminate()

	def wait(self):
		for _ in range(400):
			if self.handler.synthDoneSpeaking.calls:
				return
			time.sleep(0.01)
		self.fail("speech did not finish")

	def audio(self):
		return sum(size for kind, size in nvwave.events if kind == "audio")

	def test_voices_and_settings(self):
		voices = list(self.synth._get_availableVoices())
		self.assertIn(len(voices), (10, 11))
		self.assertEqual("dictor" in voices, len(voices) == 11)
		self.assertEqual(self.synth._get_voice(), "petrovich")
		self.synth._set_voice(voices[-1])
		self.assertEqual(self.synth._get_voice(), voices[-1])
		self.assertEqual(self.synth._get_inflection(), 50)
		self.assertIn("rateBoost", driver.SynthDriver.supportedSettings)

	def test_pauses_and_edge_silence(self):
		self.assertEqual(self.synth._settings()["trim_silence"], driver.EDGE_SILENCE)
		self.synth._set_pauses(0)
		self.assertEqual(self.synth._settings()["pauses"], 0)
		self.synth._set_pauses(100)
		self.assertEqual(self.synth._settings()["pauses"], 200)

	def test_one_stream_with_indexes_in_order(self):
		self.synth.speak(["Раз два.", commands.IndexCommand(index=1), commands.BreakCommand(time=100), "Три.", commands.IndexCommand(index=2)])
		self.wait()
		self.assertEqual([call["index"] for call in self.handler.synthIndexReached.calls], [1, 2])
		kinds = [kind for kind, _ in nvwave.events]
		self.assertEqual(kinds[-1], "idle")
		self.assertGreater(self.audio(), 0)
		self.assertEqual(len(self.handler.synthDoneSpeaking.calls), 1)

	def test_character_mode_spells_single_characters_only(self):
		self.synth.speak([commands.CharacterModeCommand(state=True), "ж", "точка"])
		self.wait()
		spelled = self.synth._engine.utterance().spell("ж").text("точка")
		self.assertEqual(self.audio(), len(self.synth._engine.render(spelled, self.synth._settings())))

	def test_rate_and_boost(self):
		self.synth._set_rate(100)
		self.synth.speak(["Мама мыла раму."])
		self.wait()
		plain = self.audio()
		nvwave.events.clear()
		self.handler.synthDoneSpeaking.calls.clear()
		self.synth._set_rateBoost(True)
		self.synth.speak(["Мама мыла раму."])
		self.wait()
		self.assertEqual(self.synth._settings()["tempo"], 300)
		self.assertEqual(self.audio(), len(self.synth._engine.render("Мама мыла раму.", self.synth._settings())))
		self.assertLess(self.audio(), plain / 2)

	def test_commands_inside_a_sequence(self):
		self.synth.speak([commands.RateCommand(newValue=0), commands.VolumeCommand(newValue=10), commands.PitchCommand(newValue=80), "Раз."])
		self.wait()
		expected = self.synth._engine.utterance().set("rate", 0).set("tempo", 100).set("volume", 10).set("tune", 80).text("Раз.")
		self.assertEqual(self.audio(), len(self.synth._engine.render(expected, self.synth._settings())))

	def test_cancel_stops_speech_and_the_next_one_runs(self):
		long = " ".join(["Раз два три четыре пять, вышел зайчик погулять."] * 40)
		self.synth.speak([long, commands.IndexCommand(index=1)])
		for _ in range(400):
			if self.audio():
				break
			time.sleep(0.005)
		self.synth.cancel()
		time.sleep(0.2)
		self.assertEqual(self.handler.synthDoneSpeaking.calls, [])
		self.assertEqual(self.handler.synthIndexReached.calls, [])
		self.assertIn("stop", [kind for kind, _ in nvwave.events])
		self.assertLess(self.audio(), len(self.synth._engine.render(long, self.synth._settings())))
		self.synth.speak(["Раз."])
		self.wait()
		self.assertEqual(len(self.handler.synthDoneSpeaking.calls), 1)

	def test_engine_messages_reach_the_log(self):
		handler.messages.clear()
		self.synth.speak(["Раз."])
		self.wait()
		self.assertTrue(any("Speaking Mouse: utterance of" in message for _, message in handler.messages))


if __name__ == "__main__":
	unittest.main()
