from setuptools import setup, find_namespace_packages

setup(
    name="cli-anything-portfolio",
    version="0.1.0",
    description="Agent-native CLI harness for Portfolio Tracker financial calculations",
    packages=find_namespace_packages(include=["cli_anything.*"]),
    install_requires=[
        "click>=8.0",
    ],
    entry_points={
        "console_scripts": [
            "cli-anything-portfolio = cli_anything.portfolio.portfolio_cli:main",
        ],
    },
    python_requires=">=3.9",
)
