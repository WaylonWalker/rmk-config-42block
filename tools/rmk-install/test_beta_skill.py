#!/usr/bin/env python3
"""Machine-readable skill reflects actual beta admission, never hypothetical routes."""
import json
import sys
import unittest
from pathlib import Path

import test_beta_review_component as fixtures

class SkillDiscovery(unittest.TestCase):
    # Use the existing exact staging/isolated owner sentinel fixture, not native hardware.
    def setUp(self):
        fixtures.ReviewComponent.setUp(self)
        self.env["PATH"]=str(Path(sys.executable).parent)+":/usr/bin:/bin"
    tearDown=fixtures.ReviewComponent.tearDown
    stage=fixtures.ReviewComponent.stage
    flags=fixtures.ReviewComponent.flags
    call=fixtures.ReviewComponent.call
    schema=fixtures.ReviewComponent.schema

    def check_skill(self, factory=False, firmware=False):
        schema=self.schema()
        raw=self.call("skill","show","--json").stdout
        skill=json.loads(raw)
        self.assertEqual(skill,json.loads(self.call("--skill","--json").stdout))
        self.assertEqual(skill["schema"],"tmk.agent.skill.v1")
        self.assertEqual(skill["source_commit"],self.source)
        self.assertEqual(skill["tag"],self.install.name)
        self.assertEqual(skill["wire_protocol"],"0.4")
        self.assertEqual(skill["entrypoint"],str(self.install/"tmk"))
        self.assertEqual(skill["registry_argv"],[str(self.install/"tmk"),"schema","--json"])
        self.assertEqual(skill["registry_schema"],schema["schema"])
        for key in ("operations","unavailable","unimplemented"):self.assertEqual(skill[key],schema[key])
        self.assertEqual(skill["component_status"]["factory"],schema["factory_component"])
        self.assertEqual(skill["component_status"]["firmware_review"],schema["firmware_review_component"])
        ids={row["id"] for row in skill["operations"]}
        self.assertFalse(ids&set(skill["unavailable"]))
        self.assertFalse(ids&set(skill["unimplemented"]))
        self.assertTrue(all(row["argv"][0]==str(self.install/"tmk") for row in skill["operations"]))
        self.assertFalse(ids&{"flash","firmware.transfer","firmware.verify-device","config.write","setup.enroll","skill.install.confirm","upgrade","rollback","uninstall","navigation.execute"})
        self.assertEqual(ids&fixtures.POLICY["FACTORY_OPERATIONS"],fixtures.POLICY["FACTORY_OPERATIONS"] if factory else set())
        self.assertEqual(ids&fixtures.POLICY["REVIEW_OPERATIONS"],fixtures.POLICY["REVIEW_OPERATIONS"] if firmware else set())
        self.assertEqual(set(skill["optional_guides"]),({"factory"} if factory else set())|({"firmware_review"} if firmware else set()))
        for guide in skill["optional_guides"].values():
            self.assertTrue(set(guide["operations"])<=ids)
        self.assertFalse(skill["installer"]["available_from_cli"])
        self.assertTrue(skill["installer"]["verify_only_default"])
        self.assertTrue(any("physical" in text or "hardware" in text for text in skill["rules"]))
        self.assertFalse(any("\x1b" in text for text in (raw,self.call("skill","show").stdout)))
        human=self.call("skill","show").stdout
        self.assertIn(str(self.install/"tmk")+" schema --json",human)
        self.assertEqual("firmware review --model ID" in human,firmware)
        self.assertEqual("factory prepare RECIPE" in human,factory)
        self.assertEqual("Optional verified Rynk 0.4 firmware review" in human,firmware)
        self.assertEqual("source-only factory component" in human,factory)
        return skill

    def test_default_registry_and_skill_have_no_optional_routes(self):
        self.stage()
        self.check_skill()
        for args in (("firmware","catalog","--json"),("factory","doctor"),("skill","install"),("skill","show","--unsupported"),("navigation","execute")):
            self.call(*args,ok=False)
        for args in (("help","skill"),("help","skill","show"),("skill","show","--help"),("schema","--help")):
            self.assertIn("--json",self.call(*args).stdout)
        for shell in ("bash","fish","zsh"):
            text=self.call("completions",shell).stdout
            self.assertNotIn("firmware",text);self.assertNotIn("factory",text)
            self.assertIn("skill",text)
            if shell=="fish":self.assertIn("__fish_seen_subcommand_from show' -l json",text)
            elif shell=="bash":self.assertIn('"skill show") COMPREPLY=( $(compgen -W "--json --help -h"',text)
            else:self.assertIn('"skill show") suggestions=(--json --help -h)',text)

    def test_combined_exact_admission_and_output_contract(self):
        self.stage("--factory-desktop-sha256",fixtures.sha(self.install/"rmk-desktop"),*self.flags())
        factory=sys.version_info>=(3,11)
        doc=self.check_skill(factory,True)
        review=doc["optional_guides"]["firmware_review"]
        self.assertEqual(review["physical_qualification"],"HOLD")
        self.assertFalse(review["transfer_admitted"])
        self.assertEqual(review["output_schemas"]["firmware.review"],["tmk.firmware-review.result.v1","tmk.firmware-review.refusal.v1"])
        self.assertEqual(review["output_schemas"]["private_receipt"],["tmk.firmware-review.private-receipt.v1"])
        human=self.call("skill","show").stdout
        self.assertIn("9-key View peripheral",human);self.assertIn("mode 0600",human)
        if factory:
            self.assertEqual(doc["optional_guides"]["factory"]["python_minimum"],"3.11")
            self.assertFalse(doc["optional_guides"]["factory"]["flash_authority"])
            self.assertEqual(doc["optional_guides"]["factory"]["output_schemas"]["build_receipt.loadable_payload"],["tmk.factory-loadable-payload.v1"])
            self.assertIn("--offline",human)
        else:
            self.assertIn("Python 3.11+",human)

    def test_component_tamper_removes_only_its_guide_and_advertised_help(self):
        self.stage("--factory-desktop-sha256",fixtures.sha(self.install/"rmk-desktop"),*self.flags())
        factory=sys.version_info>=(3,11)
        self.check_skill(factory,True)
        review=self.install/"firmware-review/tmk-firmware-review"
        raw=review.read_bytes();review.write_bytes(raw+b"tampered")
        self.check_skill(factory,False)
        self.call("help","firmware",ok=False)
        review.write_bytes(raw)
        template=self.install/"factory/template/Cargo.lock"
        template.write_bytes(template.read_bytes()+b" ")
        self.check_skill(False,True)
        self.call("help","factory",ok=False)
        self.assertIn("--receipt",self.call("help","firmware","review").stdout)

if __name__=="__main__":unittest.main(verbosity=2)
