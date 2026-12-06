import array
import os
import shutil
import subprocess
import tempfile
import threading
import time
import unittest

import speechd

MODULE = os.environ.get("SPM_SD_MODULE", "")
LONG = "Раз два три четыре пять шесть семь восемь девять десять. " * 6
WAIT = 30


def wait_for(condition, seconds=WAIT):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if condition():
            return True
        time.sleep(0.05)
    return False


class Events:
    def __init__(self):
        self.seen = []
        self.lock = threading.Lock()

    def __call__(self, callback_type, index_mark=None):
        with self.lock:
            self.seen.append(("mark", index_mark) if callback_type == speechd.CallbackType.INDEX_MARK else callback_type)

    def has(self, event):
        with self.lock:
            return event in self.seen

    def marks(self):
        with self.lock:
            return [e[1] for e in self.seen if isinstance(e, tuple)]


class SpeechDispatcherTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not os.path.isfile(MODULE):
            raise RuntimeError("SPM_SD_MODULE does not name the sd_spm module")
        cls.folder = tempfile.mkdtemp(prefix="spm-speechd-")
        folder = cls.folder
        for name in ("run", "home", "conf/modules", "log"):
            os.makedirs(os.path.join(folder, name), exist_ok=True)
        pulse = os.path.join(folder, "pulse.sock")
        cls.environment = dict(os.environ, XDG_RUNTIME_DIR=os.path.join(folder, "run"), HOME=os.path.join(folder, "home"), PULSE_SERVER="unix:" + pulse)
        with open(os.path.join(folder, "pulse.pa"), "w", encoding="utf-8") as script:
            script.write(f"load-module module-native-protocol-unix socket={pulse} auth-anonymous=1\n")
            script.write("load-module module-null-sink sink_name=capture rate=22050 channels=1 format=s16le\n")
            script.write("set-default-sink capture\n")
        cls.processes = []
        cls.start(["pulseaudio", "-n", "-F", os.path.join(folder, "pulse.pa"), "--daemonize=no", "--exit-idle-time=-1", "--use-pid-file=no"])
        if not wait_for(lambda: os.path.exists(pulse), 10):
            raise RuntimeError("pulseaudio did not start")
        cls.capture = os.path.join(folder, "capture.raw")
        cls.capture_file = open(cls.capture, "wb")
        cls.start(["parec", "-d", "capture.monitor", "--raw", "--format=s16le", "--rate=22050", "--channels=1"], stdout=cls.capture_file)
        with open(os.path.join(folder, "conf/modules/spm.conf"), "w", encoding="utf-8") as config:
            config.write('SpmSetting "fresh=1"\n')
        socket = os.path.join(folder, "speechd.sock")
        with open(os.path.join(folder, "conf/speechd.conf"), "w", encoding="utf-8") as config:
            config.write(f'AudioOutputMethod "pulse"\nAddModule "spm" "{MODULE}" "spm.conf"\nDefaultModule spm\nDefaultLanguage "ru"\n')
        cls.start(["speech-dispatcher", "-s", "-t", "0", "-c", "unix_socket", "-S", socket, "-C", os.path.join(folder, "conf"), "-L", os.path.join(folder, "log"), "-l", "4"])
        if not wait_for(lambda: os.path.exists(socket), 10):
            raise RuntimeError("speech-dispatcher did not start")
        cls.client = speechd.SSIPClient("spm-test", address="unix_socket:" + socket, autospawn=False)
        cls.client.set_output_module("spm")
        cls.client.set_language("ru")

    @classmethod
    def start(cls, command, stdout=subprocess.DEVNULL):
        cls.processes.append(subprocess.Popen(command, env=cls.environment, stdout=stdout, stderr=subprocess.DEVNULL))

    @classmethod
    def tearDownClass(cls):
        client = getattr(cls, "client", None)
        if client is not None:
            client.close()
        for process in reversed(getattr(cls, "processes", [])):
            process.terminate()
            try:
                process.wait(10)
            except subprocess.TimeoutExpired:
                process.kill()
        if hasattr(cls, "capture_file"):
            cls.capture_file.close()
        shutil.rmtree(cls.folder, ignore_errors=True)

    def setUp(self):
        self.client.set_data_mode(speechd.DataMode.TEXT)
        self.client.set_rate(0)
        self.client.set_synthesis_voice("Петрович")

    def captured(self):
        self.capture_file.flush()
        return os.path.getsize(self.capture)

    def loudness(self, start):
        with open(self.capture, "rb") as recording:
            recording.seek(start - start % 2)
            samples = array.array("h", recording.read())
        return max((abs(s) for s in samples), default=0)

    def speak(self, text, events):
        self.client.speak(text, callback=events, event_types=(speechd.CallbackType.BEGIN, speechd.CallbackType.END, speechd.CallbackType.CANCEL, speechd.CallbackType.PAUSE, speechd.CallbackType.RESUME, speechd.CallbackType.INDEX_MARK))

    def test_voices(self):
        voices = self.client.list_synthesis_voices()
        self.assertIn(len(voices), (10, 11))
        self.assertEqual(("Диктор", "ru-RU", "none") in voices, len(voices) == 11)
        self.assertIn(("Петрович", "ru-RU", "none"), voices)
        self.assertIn("spm", self.client.list_output_modules())

    def test_speech_with_marks_is_played_by_the_server(self):
        start = self.captured()
        self.client.set_data_mode(speechd.DataMode.SSML)
        events = Events()
        self.speak('<speak>Привет, <mark name="first"/>это Говорящая мышь.<mark name="second"/></speak>', events)
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.END)), events.seen)
        self.assertEqual(events.seen[0], speechd.CallbackType.BEGIN)
        self.assertEqual(events.marks(), ["first", "second"])
        self.assertTrue(wait_for(lambda: self.loudness(start) > 3000, 5))

    def test_rate_and_voices_change_the_speech(self):
        timings = []
        for rate in (0, 80):
            self.client.set_rate(rate)
            events = Events()
            began = time.monotonic()
            self.speak("Раз два три четыре пять шесть семь восемь девять десять.", events)
            self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.END)), events.seen)
            timings.append(time.monotonic() - began)
        self.assertLess(timings[1], timings[0] * 0.8, timings)
        self.client.set_synthesis_voice(self.client.list_synthesis_voices()[-1][0])
        events = Events()
        self.speak("Другой голос говорит.", events)
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.END)), events.seen)

    def test_stop_cancels_speech(self):
        events = Events()
        self.speak(LONG, events)
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.BEGIN)))
        time.sleep(0.5)
        stopped = time.monotonic()
        self.client.stop()
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.CANCEL), 5), events.seen)
        self.assertLess(time.monotonic() - stopped, 2)
        self.assertFalse(events.has(speechd.CallbackType.END))
        after = Events()
        self.speak("Снова.", after)
        self.assertTrue(wait_for(lambda: after.has(speechd.CallbackType.END)), after.seen)

    def test_pause_and_resume(self):
        events = Events()
        self.speak(LONG, events)
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.BEGIN)))
        time.sleep(1)
        self.client.pause()
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.PAUSE)), events.seen)
        time.sleep(0.5)
        self.client.resume()
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.RESUME)), events.seen)
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.END), 60), events.seen)

    def test_characters_and_keys(self):
        start = self.captured()
        self.client.char("Ж")
        self.client.key("shift_a")
        self.client.sound_icon("message")
        events = Events()
        self.speak("Готово.", events)
        self.assertTrue(wait_for(lambda: events.has(speechd.CallbackType.END)), events.seen)
        self.assertTrue(wait_for(lambda: self.loudness(start) > 3000, 5))


if __name__ == "__main__":
    unittest.main()
