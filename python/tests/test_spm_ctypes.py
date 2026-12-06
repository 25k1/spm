import os
import sys
import tempfile
import threading
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

import spm_ctypes as spm

LIBRARY = os.environ.get("SPM_LIBRARY")
PACK = os.environ.get("SPM_TEST_PACK")


def setUpModule():
	if not LIBRARY or not os.path.isfile(LIBRARY):
		raise unittest.SkipTest("no library")
	global LAST
	LAST = spm.voices(library())[-1]


def library():
	return spm.Library.load(LIBRARY)


class SettingsTest(unittest.TestCase):
	def test_catalog_matches_defaults(self):
		settings = spm.Settings(library())
		names = [info.name for info in spm.setting_infos(library())]
		self.assertEqual(len(names), len(set(names)))
		self.assertIn("speed", names)
		for info in spm.setting_infos(library()):
			self.assertIsInstance(info.kind, spm.SettingKind)
			self.assertEqual(settings[info.name], info.default)

	def test_set_reset_and_reject(self):
		settings = spm.Settings(library(), speed=4, stress=False, voice=LAST.id)
		self.assertEqual(settings["speed"], 4)
		self.assertEqual(settings["stress"], 0)
		self.assertEqual(settings["voice"], LAST.index)
		with self.assertRaises(spm.SettingError):
			settings["speed"] = 15
		with self.assertRaises(spm.SettingError):
			settings["pitch"] = 1
		with self.assertRaises(spm.SettingError):
			settings["voice"] = "nobody"
		with self.assertRaises(spm.SettingError):
			settings["speed"] = "fast"
		self.assertEqual(settings["speed"], 4)
		copy = settings.copy()
		del settings["speed"]
		self.assertIsNone(settings["speed"])
		self.assertEqual(copy["speed"], 4)
		self.assertNotEqual(copy, settings)
		self.assertIn("speed", settings)
		self.assertNotIn("pitch", settings)

	def test_voices_and_version(self):
		voices = spm.voices(library())
		self.assertEqual([v.index for v in voices], list(range(len(voices))))
		self.assertEqual((voices[9].index, voices[9].id, voices[9].name), (9, "captain", "Капитан"))
		if len(voices) == 11:
			self.assertEqual((voices[10].index, voices[10].id, voices[10].name), (10, "dictor", "Диктор"))
		else:
			self.assertEqual(len(voices), 10)
		self.assertEqual(library().voice(LAST.name).index, LAST.index)
		self.assertRegex(library().version, r"^\d+\.\d+\.\d+$")

	def test_errors_carry_the_library_message(self):
		with self.assertRaisesRegex(spm.SettingError, "^unknown setting pitch$"):
			spm.Settings(library())["pitch"]
		with self.assertRaisesRegex(spm.SettingError, "60001"):
			spm.Utterance(library()).pause(60001)
		with self.assertRaisesRegex(spm.SettingError, "speed"):
			spm.Utterance(library()).adjust("speed", 101)
		with self.assertRaisesRegex(spm.Error, "^<speak> is not closed$"):
			spm.Utterance.from_ssml("<speak>a", library())
		with self.assertRaisesRegex(spm.Error, "^line 1: expected word=replacement$"):
			spm.Dictionary.parse("без знака", library())


@unittest.skipUnless(PACK and os.path.isfile(PACK), "no resource pack")
class EngineTest(unittest.TestCase):
	@classmethod
	def setUpClass(cls):
		cls.engine = spm.Engine(PACK, library())

	@classmethod
	def tearDownClass(cls):
		cls.engine.close()

	def test_render_and_settings(self):
		default = self.engine.render("Проверка связи.")
		self.assertGreater(len(default), 0)
		self.assertEqual(len(default) % 2, 0)
		quiet = self.engine.render("Проверка связи.", volume=10)
		self.assertEqual(len(quiet), len(default))
		self.assertEqual(self.engine.render("Проверка связи.", self.engine.settings()), default)

	def test_stop_from_callback(self):
		calls = []
		completed = self.engine.speak("Раз два три четыре пять шесть семь восемь.", None, lambda data: calls.append(data) and False)
		self.assertFalse(completed)
		self.assertEqual(len(calls), 1)

	def test_callback_errors_propagate(self):
		def fail(data):
			raise RuntimeError("boom")

		with self.assertRaisesRegex(RuntimeError, "boom"):
			self.engine.speak("Проверка.", None, fail)

	def test_stress_and_preset(self):
		self.assertEqual(self.engine.stress("молоко"), "молоко'")
		preset = self.engine.preset(LAST.id)
		self.assertIsNone(preset.melody)
		self.assertTrue(0 <= preset.speed <= 9)

	def test_utterance_marks_and_breaks(self):
		marks = []
		audio = bytearray()
		utterance = self.engine.utterance().mark("start").text("Раз.").pause(100).set("voice", LAST.id).text("Два.").mark("end")
		self.assertTrue(self.engine.speak(utterance, None, lambda data: audio.extend(data) is None, lambda name, sample: marks.append((name, sample, len(audio) // 2))))
		self.assertEqual([m[0] for m in marks], ["start", "end"])
		for name, sample, delivered in marks:
			self.assertEqual(sample, delivered)
		with self.assertRaises(spm.SettingError):
			self.engine.utterance().set("speed", 15)
		with self.assertRaises(spm.SettingError):
			self.engine.utterance().pause(-5)
		with self.assertRaises(spm.Error):
			self.engine.speak(self.engine.utterance("Раз.").set("trim", 0))

	def test_mark_errors_propagate(self):
		def fail(name, sample):
			raise KeyError(name)

		with self.assertRaises(KeyError):
			self.engine.speak(self.engine.utterance().mark("x").text("Раз."), None, None, fail)

	def test_log(self):
		messages = []
		with self.assertRaises(spm.SettingError):
			spm.set_log(lambda level, message: None, 7, library())
		spm.set_log(lambda level, message: messages.append((level, message)), spm.LogLevel.DEBUG, library())
		try:
			self.engine.render("Раз.")
			self.assertIn((spm.LogLevel.DEBUG, "utterance of 1 items"), messages)
			with self.assertRaises(spm.Error):
				self.engine.speak(self.engine.utterance("Раз.").set("trim", 0))
			self.assertEqual(messages[-1][0], spm.LogLevel.WARNING)
			self.assertIn("trim", messages[-1][1])
		finally:
			spm.set_log(None, library=library())
		messages.clear()
		self.engine.render("Раз.")
		self.assertEqual(messages, [])

	def test_reset_state(self):
		first, second = "Мама мыла раму, а папа читал газету.", "Проверка связи."
		self.engine.reset_state()
		alone = self.engine.render(second)
		self.engine.render(first)
		self.engine.reset_state()
		self.assertEqual(self.engine.render(second), alone)
		self.engine.render(first)
		self.assertEqual(self.engine.render(second, fresh=True), alone)

	def test_dictionary(self):
		with self.assertRaises(spm.Error):
			spm.Dictionary.parse("без знака", self.engine.library)
		dictionary = spm.Dictionary.parse("пока=привет\nre:x=y", self.engine.library)
		self.assertEqual(len(dictionary), 2)
		self.engine.reset_state()
		expected = self.engine.render("Привет.", fresh=True)
		self.engine.add_dictionary(dictionary)
		try:
			self.assertEqual(self.engine.render("Пока.", fresh=True), expected)
		finally:
			self.engine.clear_dictionaries()
		self.assertNotEqual(self.engine.render("Пока.", fresh=True), expected)
		with tempfile.TemporaryDirectory() as folder:
			path = os.path.join(folder, "my.dic")
			with open(path, "w", encoding="utf-8") as f:
				f.write("пока=привет\n")
			self.engine.add_dictionary(path)
			try:
				self.assertEqual(self.engine.render("Пока.", fresh=True), expected)
			finally:
				self.engine.clear_dictionaries()

	def test_ssml(self):
		with self.assertRaises(spm.Error):
			self.engine.ssml("<speak>open")
		self.engine.reset_state()
		plain = self.engine.render(self.engine.utterance("Раз.").mark("m").text(" Два."), fresh=True)
		marked = self.engine.ssml('<speak>Раз.<prosody rate="x-fast" volume="+50%"><mark name="m"/></prosody> Два.</speak>')
		self.assertEqual(self.engine.render(marked, fresh=True), plain)
		with self.assertRaises(spm.SettingError):
			self.engine.utterance().adjust("voice", 10)
		self.assertGreater(len(self.engine.render(self.engine.utterance().push().adjust("speed", 50).text("Раз.").pop())), 0)

	def test_spell(self):
		self.assertGreater(len(self.engine.render(self.engine.utterance().spell("abc"))), 0)

	def test_stream_matches_speak(self):
		utterance = self.engine.ssml('<speak>Раз <mark name="m"/>два. <break time="200ms"/>Три.</speak>')
		settings = self.engine.settings(voice=LAST.id)
		audio = bytearray()
		marks = []
		self.engine.reset_state()
		self.assertTrue(self.engine.speak(utterance, settings, lambda data: audio.extend(data) is None, lambda name, sample: marks.append(spm.Mark(name, sample))))
		self.engine.reset_state()
		streamed = bytearray()
		streamed_marks = []
		with self.engine.stream(utterance, settings) as stream:
			with self.assertRaisesRegex(spm.Error, "streaming"):
				self.engine.render("Раз.")
			self.assertIsNone(stream.completed)
			self.assertEqual(self.engine.preset(LAST.id), self.engine.preset(LAST.index))
			for event in stream:
				if isinstance(event, spm.Mark):
					streamed_marks.append(event)
				else:
					streamed.extend(event)
			self.assertTrue(stream.completed)
		self.assertEqual(streamed, audio)
		self.assertEqual(streamed_marks, marks)
		self.assertEqual(len(marks), 1)
		self.assertGreater(len(self.engine.render("Раз.")), 0)

	def test_an_abandoned_stream_frees_the_engine(self):
		stream = self.engine.stream("Раз два три.")
		next(stream)
		del stream
		self.assertGreater(len(self.engine.render("Раз.")), 0)
		with self.assertRaises(spm.Error):
			self.engine.stream(self.engine.utterance().pop())
		self.assertGreater(len(self.engine.render("Раз.")), 0)

	def test_stop_from_another_thread_ends_a_stream(self):
		stream = self.engine.stream("Раз два три четыре пять. Вышел зайчик погулять. Вдруг охотник выбегает.")
		next(stream)
		worker = threading.Thread(target=self.engine.stop)
		worker.start()
		worker.join()
		self.assertEqual(list(stream), [])
		self.assertFalse(stream.completed)
		self.assertGreater(len(self.engine.render("Раз.")), 0)

	def test_closed_engine(self):
		engine = spm.Engine(PACK, library())
		with engine.stream("Раз.") as stream:
			engine.close()
			self.assertEqual(list(stream), [])
		with self.assertRaisesRegex(spm.Error, "closed"):
			engine.render("Раз.")
		engine.stop()
		engine.close()

	def test_missing_pack(self):
		with self.assertRaises(spm.Error):
			spm.Engine("/nonexistent/speakingmouse.spmres", library())


if __name__ == "__main__":
	unittest.main()
