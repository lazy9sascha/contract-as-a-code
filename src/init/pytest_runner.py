import inspect
import sys
from pathlib import Path

import pytest


def reached(error, code):
    step = error.__traceback__
    if step is not None:
        frame = step.tb_frame
        while frame is not None:
            if frame.f_code is code:
                return True
            frame = frame.f_back
        while step is not None:
            if step.tb_frame.f_code is code:
                return True
            step = step.tb_next
    exceptions = getattr(error, "exceptions", None)
    return isinstance(exceptions, tuple) and any(reached(part, code) for part in exceptions)


class SelectedFile:
    passed = False
    failed = False

    @pytest.hookimpl(tryfirst=True)
    def pytest_cmdline_main(self, config):
        if hasattr(config.option, "numprocesses"):
            config.option.numprocesses = 0
            config.option.dist = "no"
            config.option.tx = []

    def pytest_configure(self, config):
        self.root = config.rootpath

    @pytest.hookimpl(hookwrapper=True)
    def pytest_runtest_makereport(self, item, call):
        report = (yield).get_result()
        if report.when == "call" and call.excinfo is not None:
            test = getattr(item, "obj", None)
            test = getattr(getattr(test, "hypothesis", None), "inner_test", test)
            code = getattr(inspect.unwrap(test), "__code__", None)
            report.caac_test_body = reached(call.excinfo.value, code)

    def pytest_runtest_logreport(self, report):
        if report.when != "call" or hasattr(report, "wasxfail"):
            return
        path = report.nodeid.partition("::")[0]
        if (self.root / path).resolve() != selected:
            return
        if report.passed:
            self.passed = True
        elif report.failed and getattr(report, "caac_test_body", False):
            self.failed = True


selected = Path(sys.argv[-1]).resolve()
result = SelectedFile()
status = pytest.main(sys.argv[1:], plugins=[result])
if status == 1 and result.failed:
    print("\nCAAC_TEST_FAILED")
if not status and not result.passed:
    sys.exit(f"No tests passed in {sys.argv[-1]}. Skips, XFAIL and XPASS do not count.")
sys.exit(status)
