"""Imports a script that is no module of a package, so a test can call its functions."""
import importlib.util


def load_script(name, path):
    """The script at `path`, run as a module called `name`."""
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module
