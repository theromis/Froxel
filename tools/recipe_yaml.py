"""YAML syntax with JSON scalar types for Froxel's offline recipe builder."""

import re

import yaml


class RecipeLoader(yaml.SafeLoader):
    # Avoid YAML 1.1 conversions such as "on" to True or "012" to octal.
    yaml_implicit_resolvers = {}

    def compose_node(self, parent, index):
        event = self.peek_event()
        if event.anchor is not None or getattr(event, "tag", None) is not None:
            raise ValueError(f"Recipe anchors, aliases and explicit tags are unsupported {event.start_mark}")
        return super().compose_node(parent, index)

    def construct_mapping(self, node, deep=False):
        result = {}
        for key, value in node.value:
            name = self.construct_object(key, deep=deep)
            if not isinstance(name, str) or name in result:
                raise ValueError(f"Expected a unique string key {key.start_mark}")
            result[name] = self.construct_object(value, deep=deep)
        return result


for kind, pattern in [
    ("null", r"(?:null|Null|NULL|~|)"),
    ("bool", r"(?:true|True|TRUE|false|False|FALSE)"),
    ("int", r"-?(?:0|[1-9][0-9]*)"),
    ("float", r"-?(?:(?:[0-9]+\.[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?|[0-9]+[eE][+-]?[0-9]+)"),
]:
    RecipeLoader.add_implicit_resolver("tag:yaml.org,2002:" + kind, re.compile(pattern + r"\Z"), None)


def read(text):
    try:
        return yaml.load(text, Loader=RecipeLoader)
    except (yaml.YAMLError, RecursionError) as error:
        raise ValueError(f"Invalid recipe YAML: {error}") from error
