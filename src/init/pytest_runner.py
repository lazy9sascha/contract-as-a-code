import inspect
import sys
from pathlib import Path

import pytest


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
            try:
                test_code = inspect.unwrap(item.obj).__code__
            except AttributeError:
                test_code = None
            report.caac_test_body = any(
                entry.frame.code.raw is test_code for entry in call.excinfo.traceback
            )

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
